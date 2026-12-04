//! Records and enums the typed `Core` exports take and return.
//!
//! All types are immutable value snapshots with optional UniFFI derives (`--features uniffi`),
//! zero I/O, zero async, and redacting `Debug` implementations wherever secrets may appear.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::foundations::docs::Doc;
use crate::foundations::session_phase::AppPhase;
pub use crate::pages::course_page::{
    CourseGroup, CoursePage, CoursePart, CoursePlan, CourseSection, CourseView, FileLink, Lecture,
    Material,
};
use crate::pages::exams::ScheduledPaper;
use crate::pages::mess_menu::{Meal, MessItem, MessMenu, MessTable};
use crate::pages::outing::OutingRequest;
pub use crate::pages::profile::{
    Address, Contact, ContactKind, DetailSection, Field, FieldGroup, Hostel, Mentor, MentorMessage,
    Parent, Profile,
};
use crate::pages::records::{ClassSlot, Semesters};
use crate::policy::consent::ConsentAsk;
use crate::policy::handover_board::{HandoverAsker, KeyKind};
use crate::policy::page_state::PageActivity;
use crate::policy::problem::{CoreError, Problem};
use crate::policy::settings_rows::{MealWindow, Settings};
use crate::policy::sync_health::SyncHealth;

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

/// The forwarding sheet's state: `status` is None before it loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ForwardingPhase {
    Idle {
        status: Option<Forwarding>,
    },
    Busy {
        op: ForwardingOp,
        status: Option<Forwarding>,
    },
}

#[cfg_attr(feature = "uniffi", uniffi::export)]
impl ForwardingPhase {
    pub fn status(&self) -> Option<Forwarding> {
        match self {
            Self::Idle { status } | Self::Busy { status, .. } => status.clone(),
        }
    }

    /// The student's action running, if any.
    pub fn busy(&self) -> Option<ForwardingOp> {
        match self {
            Self::Idle { .. } => None,
            Self::Busy { op, .. } => Some(*op),
        }
    }

    /// Network `op` starting; None while another runs (one at a time), and for a local one,
    /// which never marks the sheet busy.
    pub fn start(&self, op: ForwardingOp) -> Option<ForwardingPhase> {
        match self {
            Self::Idle { status } if !op.local() => Some(Self::Busy {
                op,
                status: status.clone(),
            }),
            _ => None,
        }
    }

    /// `value` read from Rust, keeping the action running.
    pub fn shown(&self, value: Forwarding) -> ForwardingPhase {
        let status = Some(value);

        match self {
            Self::Idle { .. } => Self::Idle { status },
            Self::Busy { op, .. } => Self::Busy { op: *op, status },
        }
    }

    pub fn finish(&self) -> ForwardingPhase {
        Self::Idle {
            status: self.status(),
        }
    }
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

/// Platform configuration passed into `Core::new` alongside the 4 platform I/O ports.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PlatformConfig {
    pub dev: DevConfig,
    /// The name the server shows for this phone ("OnePlus CPH2573").
    pub device_label: String,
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

// ---------------------------------------------------------------------------
// Platform transport, secret, cleanup, OTP & Shell view types
// ---------------------------------------------------------------------------

/// One HTTP header; a name can repeat (`Set-Cookie`).
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Header {
    pub name: String,
    pub value: String,
}

/// One HTTP hop, headers final: the transport adds no cookies and follows no redirects.
/// No `Debug`: headers carry cookies, the body a password or OTP.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<Header>,
    pub body: Vec<u8>,
    /// The whole hop, body included.
    pub timeout_ms: u32,
    pub connect_timeout_ms: u32,
    /// A download: write the body to this file (created or truncated) and answer with
    /// [`HttpResponse::saved_size`] and no body.
    pub download_to: Option<String>,
}

/// The HTTP answer as it came (a 3xx too), every header kept, the body decompressed.
/// `url` is the request's.
///
/// UniFFI scaffolding lives in `vtop-ffi` via `#[uniffi::remote(Record)]` because UniFFI 0.32
/// expects the callback crate's `RustBuffer` on async foreign-trait direct return types.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<Header>,
    pub url: String,
    pub body: Vec<u8>,
    /// The body's size when it went to [`HttpRequest::download_to`].
    pub saved_size: Option<u64>,
}

/// A transport hop that got no answer; `reason` never holds the URL.
///
/// UniFFI scaffolding lives in `vtop-ffi` via `#[uniffi::remote(Error)]` because UniFFI 0.32
/// expects the callback crate's `RustBuffer` on foreign-trait error types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    Timeout {
        reason: String,
    },
    /// No connection: DNS, refused, unreachable.
    Connect {
        reason: String,
    },
    Other {
        reason: String,
    },
}

impl fmt::Display for TransportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Timeout { reason } | Self::Connect { reason } | Self::Other { reason } => {
                formatter.write_str(reason)
            }
        }
    }
}

impl std::error::Error for TransportError {}

#[cfg(feature = "uniffi")]
impl From<uniffi::UnexpectedUniFFICallbackError> for TransportError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Other {
            reason: error.reason,
        }
    }
}

/// Why a secret seal/open call failed (the Keystore didn't answer); never holds the secret.
///
/// UniFFI scaffolding lives in `vtop-ffi` via `#[uniffi::remote(Error)]` because UniFFI 0.32
/// expects the callback crate's `RustBuffer` on foreign-trait error types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretError {
    Unavailable { reason: String },
}

impl fmt::Display for SecretError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable { reason } => formatter.write_str(reason),
        }
    }
}

impl std::error::Error for SecretError {}

#[cfg(feature = "uniffi")]
impl From<uniffi::UnexpectedUniFFICallbackError> for SecretError {
    fn from(error: uniffi::UnexpectedUniFFICallbackError) -> Self {
        Self::Unavailable {
            reason: error.reason,
        }
    }
}

/// Result of opening a sealed secret through `SecretPort::open`.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SecretOpen {
    Opened {
        plain: Vec<u8>,
    },
    /// Sealed under another key (restored onto another phone, or key gone after reinstall),
    /// or malformed ciphertext: will never open here.
    WrongKey,
    /// Temporary Keystore failure: the ciphertext stays on disk and may open on the next try.
    Unavailable {
        reason: String,
    },
}

impl fmt::Debug for SecretOpen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Opened { .. } => f.debug_struct("Opened").field("plain", &REDACTED).finish(),
            Self::WrongKey => f.write_str("WrongKey"),
            Self::Unavailable { reason } => f
                .debug_struct("Unavailable")
                .field("reason", reason)
                .finish(),
        }
    }
}

/// Platform-side cleanup actions requested by the core.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum PlatformCleanup {
    ClearWebViewCookies,
    RescheduleBackgroundSync,
    /// The last student's things went: drop what the app shows of them (Gmail, forwarding).
    StudentForgotten,
    /// Forwarding or Gmail may have changed (an address moved, Google refused): read both again.
    MailSourcesChanged,
}

/// One UDP datagram received; `ip` without a scope.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Datagram {
    pub ip: String,
    pub port: u16,
    pub data: Vec<u8>,
}

/// One message on the account-proof WebSocket.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ProofFrame {
    /// The tlsn session, either way.
    Binary { data: Vec<u8> },
    /// The engine's last message: proved, or why not.
    Text { text: String },
}

/// What opening the account-proof WebSocket gave.
///
/// UniFFI scaffolding lives in `vtop-ffi` via `#[uniffi::remote(Enum)]` because UniFFI 0.32
/// expects the callback crate's `RustBuffer` on async foreign-trait direct return types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProofOpened {
    Open {
        id: u64,
    },
    /// The server refused before the upgrade: its status and `{ code, error }` body.
    Refused {
        status: u16,
        body: Vec<u8>,
    },
}

/// The security-OTP challenge the app's sheet shows.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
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
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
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
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum AutofillStep {
    /// It watches the mail: the sheet stays its pill until a code comes or the wait ends.
    Watching,
    /// Put `code` in the field and submit it.
    Fill { code: String },
    /// It stopped watching this round. `open`: nothing more will come by itself, so the sheet
    /// opens for the student to type the code.
    Ended { open: bool },
}

/// What the shell shows of the core, as one snapshot.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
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
    /// The OTP prompt open now.
    pub otp: Option<OtpChallenge>,
}

/// The shell before the core started: `settings` (read from disk), and nothing else yet.
#[cfg_attr(feature = "uniffi", uniffi::export)]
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
    pub fn set_settings(&mut self, settings: Settings) {
        self.sync_health =
            SyncHealth::parse(settings.sync_paused.as_deref(), settings.sync_otp_misses);
        self.sync_paused = match &self.sync_health {
            SyncHealth::Paused { reason } => Some(reason.text()),
            SyncHealth::Active { .. } => None,
        };
        self.settings = settings;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_redacted_in_debug_across_contract_types() {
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

        let opened = SecretOpen::Opened {
            plain: b"top-secret-password".to_vec(),
        };
        assert!(!format!("{opened:?}").contains("top-secret-password"));
    }

    #[test]
    fn connectivity_rules() {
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
        let unmetered = ProofConnectivity {
            unmetered: true,
            validated: false,
            cellular: true,
        };
        assert!(unmetered.allows_proof(false));
        let wifi = ProofConnectivity {
            unmetered: false,
            validated: true,
            cellular: false,
        };
        assert!(wifi.allows_proof(false));
        let unvalidated = ProofConnectivity {
            unmetered: false,
            validated: false,
            cellular: false,
        };
        assert!(!unvalidated.allows_proof(true));

        let ctx = FlowCtx::unattended("sync.bg");
        assert_eq!(ctx.id, "sync.bg");
        assert!(ctx.unattended);
    }

    fn forwarding_off() -> Forwarding {
        Forwarding::Off {
            sender: VTOP_OTP_SENDER.into(),
            readiness: ForwardingReadiness::Off,
            uses: ForwardingReadiness::Off.uses(),
        }
    }

    fn forwarding_waiting(step: SetupStep) -> Forwarding {
        Forwarding::Waiting {
            address: "otp+x@vmate.aster0.dev".into(),
            sender: VTOP_OTP_SENDER.into(),
            confirmation: None,
            last_mail_at: Some(10),
            readiness: ForwardingReadiness::NeedsFilter,
            uses: ForwardingReadiness::NeedsFilter.uses(),
            step,
            college_mail: None,
        }
    }

    fn forwarding_on(
        hint: Option<ForwardingHint>,
        confirmation: Option<GmailConfirmation>,
    ) -> Forwarding {
        Forwarding::On {
            address: "otp+x@vmate.aster0.dev".into(),
            sender: VTOP_OTP_SENDER.into(),
            last_otp_at: Some(20),
            last_mail_at: Some(20),
            readiness: ForwardingReadiness::Ready,
            uses: ForwardingReadiness::Ready.uses(),
            hint,
            confirmation,
            college_mail: None,
        }
    }

    #[test]
    fn one_network_action_at_a_time_and_local_writes_never_mark_busy() {
        let idle = ForwardingPhase::Idle {
            status: Some(forwarding_waiting(SetupStep::Filter)),
        };
        let busy = idle.start(ForwardingOp::TurnOff).unwrap();
        assert_eq!(busy.busy(), Some(ForwardingOp::TurnOff));
        assert_eq!(busy.start(ForwardingOp::Setup), None);
        for op in [
            ForwardingOp::Confirm,
            ForwardingOp::IgnoreConfirm,
            ForwardingOp::Dismiss,
            ForwardingOp::MarkDone,
        ] {
            assert_eq!(idle.start(op), None, "{op:?}");
        }
    }

    #[test]
    fn results_keep_the_action_until_it_finishes() {
        let busy = ForwardingPhase::Busy {
            op: ForwardingOp::TurnOff,
            status: Some(forwarding_waiting(SetupStep::Filter)),
        };
        let shown = busy.shown(forwarding_off());
        assert_eq!(
            shown,
            ForwardingPhase::Busy {
                op: ForwardingOp::TurnOff,
                status: Some(forwarding_off())
            }
        );
        assert_eq!(
            shown.finish(),
            ForwardingPhase::Idle {
                status: Some(forwarding_off())
            }
        );
    }

    #[test]
    fn a_quiet_check_on_return_only_when_something_is_awaited() {
        let confirm = GmailConfirmation {
            confirm_by: ConfirmBy::Link {
                link: "https://mail.google.com/c".into(),
            },
            requester: Some("a@vitapstudent.ac.in".into()),
            sent_at: 30,
            from: ConfirmFrom::CollegeInbox,
        };
        assert!(forwarding_waiting(SetupStep::Filter).worth_quiet_check());
        assert!(!forwarding_waiting(SetupStep::Rejoining).worth_quiet_check());
        assert!(!forwarding_on(None, None).worth_quiet_check());
        assert!(forwarding_on(Some(ForwardingHint::TypedOtp { at: 30 }), None).worth_quiet_check());
        assert!(forwarding_on(None, Some(confirm)).worth_quiet_check());
        assert!(!forwarding_off().worth_quiet_check());
    }
}
