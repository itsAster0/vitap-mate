//! The app's VTOP work as the student lives it: each run (opening a page, a pull, the
//! background sweep, a sign-in) as a short chain of steps, e.g. "Timetable", "Sign in → OTP →
//! Timetable" or "Timetable (not signed in) → Sign in → OTP → Timetable". [`runs_of`] is the one
//! mapping from the log's technical events to these steps:
//!
//! - a `core.<call>` span (closed with `ms` and `outcome`) that talked to VTOP is a step named
//!   after its page (`fetch_timetable` → "Timetable", `sign_in` → "Sign in"); its `start` line
//!   shows it running before any answer;
//! - `fetch.queue` `queued` marks a page waiting for a lane, until `started`;
//! - `session expired, signing in again` (core) ends that step as not signed in and starts
//!   "Sign in"; `rust.auth` stages end it, turn it into "OTP" or fail it;
//! - `rust.network` responses are the pages fetched in a step; none in an ok step: served cached;
//! - `route used` / `route failed` lines give the run's route and fallback;
//! - a later `*.submit_otp` / `*.resend_otp` / `otp.cancel` flow settles the waiting OTP step,
//!   and the refreshes it sets off (trigger `otp`, or opens right after a sign-in) join that run.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::policy::route_plan::Route;
use crate::policy::source_plan::DataSource;

/// A line's level, lowest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    /// An unknown level reads as info.
    pub fn parse(text: &str) -> Self {
        match text.to_ascii_lowercase().as_str() {
            "trace" => Self::Trace,
            "debug" => Self::Debug,
            "warn" => Self::Warn,
            "error" => Self::Error,
            _ => Self::Info,
        }
    }
}

/// Who wrote a line: Kotlin's `Log` (through the FFI's `log_event`) or Rust itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum LogOrigin {
    Kotlin,
    Rust,
}

/// The field and value the FFI's `log_event` adds to every Kotlin line. A line's `src` can't
/// tell: both sides write `flow`, `ui.*`, `sync` and `core`.
pub const KOTLIN_MARK: (&str, &str) = ("origin", "kotlin");

/// One line: `t` epoch ms, `src`, `msg`, the optional `flow`, `regno`, `ms` (a span's close or
/// a flow's end) and `outcome` (`ok` or an error kind); every other field, as text, in `fields`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct LogLine {
    pub t: i64,
    pub level: LogLevel,
    pub src: String,
    pub msg: String,
    pub flow: Option<String>,
    pub regno: Option<String>,
    pub ms: Option<i64>,
    pub outcome: Option<String>,
    pub fields: HashMap<String, String>,
    /// Lines from before the mark was written read as Rust.
    pub origin: LogOrigin,
    /// A `route used` or `route failed` line.
    pub route: bool,
}

impl LogLine {
    /// One JSON line; None when it is not a JSON object (a torn or corrupt line).
    pub fn parse(text: &str) -> Option<Self> {
        let mut obj: Map<String, Value> = serde_json::from_str(text).ok()?;
        let mut text_of = |key: &str| obj.remove(key).and_then(|value| as_text(&value));
        let t = text_of("t").and_then(|t| t.parse().ok()).unwrap_or(0);
        let level = LogLevel::parse(&text_of("l").unwrap_or_default());
        let src = text_of("src").unwrap_or_default();
        let msg = text_of("msg").unwrap_or_default();
        let flow = text_of("flow");
        let regno = text_of("regno");
        // Rust writes ms as a number, Kotlin's flow() as a string.
        let ms = text_of("ms").and_then(|ms| ms.parse().ok());
        let outcome = text_of("outcome");
        let origin = if text_of(KOTLIN_MARK.0).as_deref() == Some(KOTLIN_MARK.1) {
            LogOrigin::Kotlin
        } else {
            LogOrigin::Rust
        };
        let route = msg == ROUTE_USED
            || msg.starts_with(ROUTE_FAILED)
            || msg == VITIAN_USED
            || msg == VITIAN_FROM_OUTAGE
            || msg == VITIAN_FROM_EXPIRED
            || msg == VITIAN_EXPIRED
            || msg == VITIAN_FAILED;
        let fields = obj
            .iter()
            .filter_map(|(key, value)| Some((key.clone(), as_text(value)?)))
            .collect();
        Some(Self {
            t,
            level,
            src,
            msg,
            flow,
            regno,
            ms,
            outcome,
            fields,
            origin,
            route,
        })
    }

    pub fn field(&self, key: &str) -> Option<&str> {
        self.fields.get(key).map(String::as_str)
    }

    /// At `min` or above and holding `text` (lowercase) in its message, src, flow or a field.
    pub fn matches(&self, min: LogLevel, text: &str) -> bool {
        let has = |value: &str| value.to_lowercase().contains(text);
        self.level >= min
            && (text.is_empty()
                || has(&self.msg)
                || has(&self.src)
                || self.flow.as_deref().is_some_and(has)
                || self.fields.values().any(|value| has(value)))
    }

    /// Kotlin's `flow()` start or end line.
    pub fn flow_event(&self) -> Option<&str> {
        (self.src == "flow").then(|| self.field("ev")).flatten()
    }
}

/// A value as text; null is none, nested objects and arrays stay JSON.
fn as_text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}

const ENDS: [&str; 3] = ["done", "failed", "cancelled"];

/// One flow: its lines in order, and what its first and end lines say.
#[derive(Debug, Clone)]
pub struct Flow {
    pub id: String,
    pub name: String,
    pub start_t: i64,
    /// None while it runs, or when the end line is missing.
    pub ms: Option<i64>,
    pub outcome: Option<String>,
    pub lines: Vec<LogLine>,
}

/// A flow at or over this many ms is slow (the Inspector's "Slow" chip and amber bar).
// shortcut: fixed, make it a `TunableKey` when someone wants to move it.
pub const SLOW_MS: i64 = 2_000;

impl Flow {
    /// `since` is when this process started: a flow from before it without an end was cut off.
    pub fn summary(&self, since: i64) -> FlowSummary {
        let warning = self
            .lines
            .iter()
            .rev()
            .find(|line| line.level >= LogLevel::Warn);
        let state = match self.outcome.as_deref() {
            None if self.start_t < since => FlowState::CutOff,
            None => FlowState::Running,
            Some("ok") => FlowState::Done,
            Some("cancelled") => FlowState::Cancelled,
            Some(_) => FlowState::Failed,
        };
        FlowSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            start_t: self.start_t,
            ms: self.ms,
            outcome: self.outcome.clone(),
            lines: self.lines.len() as u32,
            last_warning: warning.map(|line| format!("{}: {}", line.src, line.msg)),
            route: route_of(&self.lines),
            route_kind: route_kind_of(&self.lines),
            source: source_of(&self.lines),
            fallback: fallback_of(&self.lines),
            state,
            slow: self.ms.is_some_and(|ms| ms >= SLOW_MS),
        }
    }
}

/// How a flow went, from its end line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum FlowState {
    Running,
    Done,
    Cancelled,
    Failed,
    /// No end line, and it started before this process: the app was closed under it.
    CutOff,
}

/// A flow as the Inspector lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FlowSummary {
    pub id: String,
    pub name: String,
    pub start_t: i64,
    /// None while it runs, or when its end line is missing.
    pub ms: Option<i64>,
    /// `ok`, `cancelled` or the error kind; None without an end line.
    pub outcome: Option<String>,
    /// How many lines it logged.
    pub lines: u32,
    /// "src: msg" of its last warning or error.
    pub last_warning: Option<String>,
    /// "Direct", "Data saver" or "VITian": its last source/route used; None when no call ran.
    pub route: Option<String>,
    /// Typed VTOP route corresponding to [`Self::route`]; None when VITian or no VTOP call.
    pub route_kind: Option<Route>,
    /// Typed upstream source (`Vtop` or `Vitian`); None when no network source answered.
    pub source: Option<DataSource>,
    /// "Data saver failed — switched to Direct" or "VTOP expired — used VITian" after a fallback.
    pub fallback: Option<String>,
    pub state: FlowState,
    /// It took [`SLOW_MS`] or more.
    pub slow: bool,
}

/// The Inspector's outcome chips.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum FlowFilter {
    Any,
    Failed,
    Running,
    Slow,
}

impl FlowFilter {
    pub fn admits(self, flow: &FlowSummary) -> bool {
        match self {
            Self::Any => true,
            Self::Failed => flow.state == FlowState::Failed,
            Self::Running => flow.state == FlowState::Running,
            Self::Slow => flow.slow,
        }
    }
}

/// The Inspector's list: the flows shown, and what each chip would show.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FlowList {
    /// Those matching the level, text and filter, newest first.
    pub flows: Vec<FlowSummary>,
    /// Every flow in the lines, before any filter (none yet, or none match).
    pub total: u32,
    /// Of the flows matching the level and text, how many [`FlowFilter::Failed`],
    /// [`FlowFilter::Running`] and [`FlowFilter::Slow`] would show.
    pub failed: u32,
    pub running: u32,
    pub slow: u32,
    /// [`SLOW_MS`], for the chip's label.
    pub slow_ms: i64,
}

/// The flows with a line at `min` or above holding `text` (lowercase), then `filter`.
pub fn list_flows(
    flows: &[Flow],
    min: LogLevel,
    text: &str,
    filter: FlowFilter,
    since: i64,
) -> FlowList {
    let matching: Vec<FlowSummary> = flows
        .iter()
        .filter(|flow| flow.lines.iter().any(|line| line.matches(min, text)))
        .map(|flow| flow.summary(since))
        .collect();
    let count = |filter: FlowFilter| matching.iter().filter(|f| filter.admits(f)).count() as u32;
    FlowList {
        total: flows.len() as u32,
        failed: count(FlowFilter::Failed),
        running: count(FlowFilter::Running),
        slow: count(FlowFilter::Slow),
        slow_ms: SLOW_MS,
        flows: matching.into_iter().filter(|f| filter.admits(f)).collect(),
    }
}

/// The Flow Log's source chips.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum LineSource {
    Both,
    Kotlin,
    Rust,
}

impl LineSource {
    pub fn admits(self, origin: LogOrigin) -> bool {
        match self {
            Self::Both => true,
            Self::Kotlin => origin == LogOrigin::Kotlin,
            Self::Rust => origin == LogOrigin::Rust,
        }
    }
}

/// When a line landed in its flow, for the Flow Log's timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FlowTick {
    /// Since the flow's first line.
    pub offset_ms: i64,
    pub level: LogLevel,
    pub route: bool,
}

/// One flow: the lines asked for, and a tick for every line it logged.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct FlowDetail {
    pub summary: FlowSummary,
    /// At `min` or above, holding the text, from the source asked.
    pub lines: Vec<LogLine>,
    pub ticks: Vec<FlowTick>,
}

/// `flow`'s lines at `min` or above holding `text` (lowercase) from `source`.
pub fn flow_detail(
    flow: Flow,
    min: LogLevel,
    text: &str,
    source: LineSource,
    since: i64,
) -> FlowDetail {
    let summary = flow.summary(since);
    let ticks = flow
        .lines
        .iter()
        .map(|line| FlowTick {
            offset_ms: line.t.saturating_sub(flow.start_t).max(0),
            level: line.level,
            route: line.route,
        })
        .collect();
    let lines = flow
        .lines
        .into_iter()
        .filter(|line| line.matches(min, text) && source.admits(line.origin))
        .collect();
    FlowDetail {
        summary,
        lines,
        ticks,
    }
}

/// Lines grouped by flow, newest first (by where each starts in the log, not its clock time,
/// which jumps when the phone's clock is changed). A flow's name comes from Kotlin's `flow()`
/// start line (`step`), else its first line's src; its ms and outcome from the end line.
pub fn group_flows<'a>(lines: impl IntoIterator<Item = &'a LogLine>) -> Vec<Flow> {
    let mut order: Vec<&str> = Vec::new();
    let mut by_flow: HashMap<&str, Vec<LogLine>> = HashMap::new();
    for line in lines {
        let Some(id) = line.flow.as_deref() else {
            continue;
        };
        by_flow
            .entry(id)
            .or_insert_with(|| {
                order.push(id);
                Vec::new()
            })
            .push(line.clone());
    }
    order
        .into_iter()
        .rev()
        .filter_map(|id| {
            let lines = by_flow.remove(id)?;
            let first = lines.first()?;
            let start = lines.iter().find(|line| line.flow_event() == Some("start"));
            let end = lines
                .iter()
                .rev()
                .find(|line| line.flow_event().is_some_and(|ev| ENDS.contains(&ev)));
            let step = |line: &LogLine| line.field("step").map(str::to_string);
            let name = start
                .and_then(step)
                .or_else(|| end.and_then(step))
                .unwrap_or_else(|| first.src.clone());
            let start_t = first.t;
            let ms = end.and_then(|end| {
                end.ms
                    .or_else(|| lines.iter().rev().find_map(|line| line.ms))
            });
            let outcome = end.and_then(|end| {
                end.outcome.clone().or_else(|| {
                    end.flow_event()
                        .map(|ev| if ev == "done" { "ok" } else { ev }.to_string())
                })
            });
            Some(Flow {
                id: id.to_string(),
                name,
                start_t,
                ms,
                outcome,
                lines,
            })
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum StepState {
    Done,
    Running,
    WaitingOtp,
    Failed,
    Skipped,
    Cached,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum RunTrigger {
    Opened,
    Pulled,
    Retried,
    Automatic,
    Returned,
    AfterOtp,
    SignedIn,
    Tapped,
}

/// Who set a run off: the student, or the app on its own (Activity's "Yours" / "Background").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum RunKind {
    User,
    Background,
}

/// One VTOP response: its page in words ("Attendance"), HTTP status and ms.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct PageHit {
    pub name: String,
    pub status: String,
    /// True when the HTTP status is 2xx or 3xx.
    pub ok: bool,
    pub ms: Option<i64>,
}

impl PageHit {
    /// Whether an HTTP status string represents a successful/redirect response (`2xx` or `3xx`).
    pub fn is_ok_status(status: &str) -> bool {
        status.starts_with('2') || status.starts_with('3')
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct RunStep {
    pub label: String,
    pub state: StepState,
    pub start_t: i64,
    /// None while it runs or waits.
    pub end_t: Option<i64>,
    /// A few words: why it failed or was skipped, or a note ("2 tries").
    pub reason: Option<String>,
    pub pages: Vec<PageHit>,
    /// Steps of one kind in a row ("Class history" × 5) fold into one.
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct Run {
    /// The first flow's id (for the Inspector).
    pub id: String,
    pub flows: Vec<String>,
    pub title: String,
    pub trigger: RunTrigger,
    pub start_t: i64,
    pub steps: Vec<RunStep>,
    /// How answers came: "Direct", "Data saver" or "VITian"; None before any did.
    pub route: Option<String>,
    /// Typed VTOP route corresponding to [`Self::route`]; None for VITian or before any did.
    pub route_kind: Option<Route>,
    /// Typed upstream source (`Vtop` or `Vitian`); None before any answered.
    pub source: Option<DataSource>,
    /// "Data saver failed — switched to Direct" or "VTOP expired — used VITian" after a fallback.
    pub fallback: Option<String>,
    /// A flow of it started in this process and hasn't ended: running even between its calls.
    pub live: bool,
    /// A step runs, or it is live and not waiting for the OTP.
    pub running: bool,
    /// Its last step waits for the OTP.
    pub waiting: bool,
    /// Its last step failed.
    pub failed: bool,
    /// Its last step's end; None while it runs.
    pub end_t: Option<i64>,
    /// Routine: ended well without asking VTOP anything new (every step cached or skipped, or
    /// a background sync that found nothing new), so Activity can fold it away.
    pub quiet: bool,
    /// True when this run is a periodic background sync (`"Background sync"`).
    pub is_background_sync: bool,
    pub kind: RunKind,
}

impl Run {
    /// Sets `running`, `waiting`, `failed`, `end_t`, `quiet` and `kind` from the rest.
    pub fn derive(mut self) -> Self {
        let last = self.steps.last().map(|step| step.state);
        self.waiting = last == Some(StepState::WaitingOtp);
        self.failed = last == Some(StepState::Failed);
        self.running = self
            .steps
            .iter()
            .any(|step| step.state == StepState::Running)
            || (self.live && !self.waiting);
        self.end_t = if self.running {
            None
        } else {
            self.steps.iter().filter_map(|step| step.end_t).max()
        };
        let routine = |step: &RunStep| matches!(step.state, StepState::Cached | StepState::Skipped);
        self.quiet = !self.running
            && !self.waiting
            && !self.failed
            && !self.steps.is_empty()
            && (self.steps.iter().all(routine)
                || self
                    .steps
                    .last()
                    .is_some_and(|step| step.label == NOTHING_NEW));
        self.is_background_sync = self.title == BACKGROUND_SYNC;
        if self.route_kind.is_none() {
            self.route_kind = self.route.as_deref().and_then(Route::parse_log);
        }
        if self.source.is_none() {
            self.source = match self.route.as_deref() {
                Some(route) if route.eq_ignore_ascii_case(DataSource::Vitian.display_name()) => {
                    Some(DataSource::Vitian)
                }
                Some(_) => Some(DataSource::Vtop),
                None => None,
            };
        }
        // Saved runs from before background pages were `Automatic` still carry `Tapped`.
        self.kind = if self.trigger == RunTrigger::Automatic || self.is_background_sync {
            RunKind::Background
        } else {
            RunKind::User
        };
        self
    }
}

const OTP_WINDOW_MS: i64 = 15 * 60_000;
const FOLLOW_OTP_MS: i64 = 120_000;
const FOLLOW_SIGN_IN_MS: i64 = 20_000;
const SIGN_IN: &str = "Sign in";
const BACKGROUND_SYNC: &str = "Background sync";
const NOTHING_NEW: &str = "Nothing new";
const OTP: &str = "OTP";
const NOT_SOLVED: &str = "otp not solved: ";
const NET: &str = "rust.network";
const ROUTE_USED: &str = "route used";
const ROUTE_FAILED: &str = "route failed";
const VITIAN_USED: &str = "page fetched from vitian";
const VITIAN_FROM_OUTAGE: &str = "vtop failed: asking vitian";
const VITIAN_FROM_EXPIRED: &str = "vtop expired: asking vitian";
const VITIAN_EXPIRED: &str = "vitian session expired";
const VITIAN_FAILED: &str = "vitian failed";
const VITIAN_HOST: &str = "mobileapp.vitap.ac.in/";
const AUTH: &str = "rust.auth";
const QUEUE: &str = "fetch.queue";
/// A running step's note while its page waits for a lane.
pub const WAITING: &str = "Waiting for another page to finish";
const STARTS: [&str; 2] = ["refreshing", "fetching"];
const FOLDS: [StepState; 3] = [StepState::Done, StepState::Cached, StepState::Running];

struct MStep {
    label: String,
    state: StepState,
    start_t: i64,
    end_t: Option<i64>,
    reason: Option<String>,
    pages: Vec<PageHit>,
    cached: bool,
    retries: u32,
}

impl MStep {
    fn new(label: &str, state: StepState, start_t: i64) -> Self {
        Self {
            label: label.to_string(),
            state,
            start_t,
            end_t: None,
            reason: None,
            pages: Vec::new(),
            cached: false,
            retries: 0,
        }
    }

    fn end(&mut self, state: StepState, t: i64, reason: Option<&str>) {
        self.state = state;
        self.end_t = Some(t);
        // Fetch all queues its other pages during this step: they waited, not it.
        if self.reason.as_deref() == Some(WAITING) {
            self.reason = None;
        }
        if let Some(reason) = reason {
            self.reason = Some(reason.to_string());
        }
    }

    fn freeze(self) -> RunStep {
        let tries = (self.retries > 0).then(|| format!("{} tries", self.retries + 1));
        RunStep {
            label: self.label,
            state: self.state,
            start_t: self.start_t,
            end_t: self.end_t,
            reason: self.reason.or(tries),
            pages: self.pages,
            count: 1,
        }
    }
}

struct MRun {
    id: String,
    title: String,
    trigger: RunTrigger,
    start_t: i64,
    flows: Vec<String>,
    steps: Vec<MStep>,
    route: Option<String>,
    route_kind: Option<Route>,
    source: Option<DataSource>,
    fallback: Option<String>,
    otp_accepted_at: Option<i64>,
    signed_in_at: Option<i64>,
    live: bool,
}

impl MRun {
    fn new(id: &str, title: &str, trigger: RunTrigger, start_t: i64, steps: Vec<MStep>) -> Self {
        Self {
            id: id.to_string(),
            title: title.to_string(),
            trigger,
            start_t,
            flows: vec![id.to_string()],
            steps,
            route: None,
            route_kind: None,
            source: None,
            fallback: None,
            otp_accepted_at: None,
            signed_in_at: None,
            live: false,
        }
    }

    fn freeze(self) -> Run {
        // "Class history" × 5: one step.
        let mut folded: Vec<RunStep> = Vec::new();
        for step in self.steps.into_iter().map(MStep::freeze) {
            match folded.last_mut() {
                Some(last)
                    if last.label == step.label
                        && last.state == step.state
                        && FOLDS.contains(&step.state) =>
                {
                    last.end_t = step.end_t.or(last.end_t);
                    last.pages.extend(step.pages);
                    last.count += 1;
                }
                _ => folded.push(step),
            }
        }
        Run {
            id: self.id,
            flows: self.flows,
            title: self.title,
            trigger: self.trigger,
            start_t: self.start_t,
            steps: folded,
            route: self.route,
            route_kind: self.route_kind,
            source: self.source,
            fallback: self.fallback,
            live: self.live,
            running: false,
            waiting: false,
            failed: false,
            end_t: None,
            quiet: false,
            is_background_sync: false,
            kind: RunKind::User,
        }
        .derive()
    }
}

/// Whether `step` is an OTP prompt a flow at `t` (shortly after) answers.
fn waits_at(step: &MStep, t: i64) -> bool {
    step.state == StepState::WaitingOtp && (0..=OTP_WINDOW_MS).contains(&(t - step.start_t))
}

/// The OTP steps a flow at `t` answers.
fn waiting_at(runs: &mut [MRun], t: i64) -> impl Iterator<Item = &mut MStep> {
    runs.iter_mut()
        .flat_map(|run| &mut run.steps)
        .filter(move |step| waits_at(step, t))
}

fn ends_flow(line: &LogLine) -> bool {
    line.flow_event().is_some_and(|ev| ENDS.contains(&ev))
}

/// Runs in `flows` (newest first, in log order), newest first. A flow that never ended and
/// started before `since` (the process start) was cut off: its running steps show interrupted.
pub fn runs_of(flows: &[Flow], since: i64) -> Vec<Run> {
    let mut runs: Vec<MRun> = Vec::new();
    // Background syncs that finished: when, and how many changes they notified (joined below).
    let mut notified: Vec<(&Flow, &str)> = Vec::new();
    // Oldest first, in the order the log has them: a phone clock set back later can't reorder runs.
    for f in flows.iter().rev() {
        let name = f.name.as_str();
        let end = f
            .lines
            .iter()
            .rev()
            .find(|line| ends_flow(line))
            .map(|line| line.t);
        if name.starts_with("forwarding.") {
            continue;
        }
        if name == "sync.background" {
            // The worker's own flow: a run of its own when it stopped before VTOP, else only
            // the count it notified, added to its pages' run.
            let sync = |line: &&LogLine| line.src == "sync";
            if let Some(skipped) = f
                .lines
                .iter()
                .filter(sync)
                .find(|l| l.msg.starts_with("skipped: "))
            {
                let mut step = MStep::new(BACKGROUND_SYNC, StepState::Skipped, f.start_t);
                step.end(
                    StepState::Skipped,
                    skipped.t,
                    skipped.msg.strip_prefix("skipped: "),
                );
                runs.push(MRun::new(
                    &f.id,
                    BACKGROUND_SYNC,
                    RunTrigger::Automatic,
                    f.start_t,
                    vec![step],
                ));
            }
            if let Some(count) = f
                .lines
                .iter()
                .filter(sync)
                .find(|line| line.msg == "background done")
                .and_then(|line| line.field("notified"))
            {
                notified.push((f, count));
            }
            continue;
        }
        if name.ends_with(".submit_otp") && !name.starts_with("vitian.") {
            for run in &mut runs {
                let mut accepted = false;
                for step in run
                    .steps
                    .iter_mut()
                    .filter(|step| waits_at(step, f.start_t))
                {
                    match f.outcome.as_deref() {
                        None => step.reason = Some("Checking the code".into()),
                        Some("ok") => {
                            step.state = StepState::Done;
                            step.end_t = end;
                            step.reason = None;
                            accepted = true;
                        }
                        Some(outcome) => step.reason = Some(reason_of(outcome).into()),
                    }
                }
                if accepted {
                    run.otp_accepted_at = end;
                    if run.trigger == RunTrigger::SignedIn {
                        run.signed_in_at = end;
                    }
                }
            }
            continue;
        }
        if name.ends_with(".resend_otp") && !name.starts_with("vitian.") {
            if f.outcome.as_deref() == Some("ok") {
                for step in waiting_at(&mut runs, f.start_t) {
                    step.reason = Some("New code sent".into());
                }
            }
            continue;
        }
        if (name == "otp.cancel" || name.ends_with(".cancel_otp")) && !name.starts_with("vitian.") {
            for step in waiting_at(&mut runs, f.start_t) {
                step.state = StepState::Skipped;
                step.end_t = Some(f.start_t);
                step.reason = Some("Cancelled".into());
            }
            continue;
        }
        let steps = steps_of(f, since);
        if steps.is_empty() {
            continue;
        }
        let title = title_of(f, &steps);
        let trigger = trigger_of(f);
        let within = |at: Option<i64>, window: i64| {
            at.is_some_and(|at| (0..=window).contains(&(f.start_t - at)))
        };
        let host = match trigger {
            RunTrigger::AfterOtp => {
                let near = |run: &MRun| within(run.otp_accepted_at, FOLLOW_OTP_MS);
                runs.iter()
                    .rposition(|run| near(run) && run.title == title)
                    .or_else(|| runs.iter().rposition(near))
            }
            RunTrigger::Opened => runs
                .iter()
                .rposition(|run| within(run.signed_in_at, FOLLOW_SIGN_IN_MS)),
            _ => None,
        };
        let at = host.unwrap_or_else(|| {
            runs.push(MRun::new(&f.id, &title, trigger, f.start_t, Vec::new()));
            runs.len() - 1
        });
        let Some(run) = runs.get_mut(at) else {
            continue;
        };
        let first = run.steps.len();
        run.steps.extend(steps);
        // Background sync's auto-fill gave up on the OTP: why, on its step.
        if let Some(line) = f
            .lines
            .iter()
            .rev()
            .find(|line| line.src == "sync" && line.msg.starts_with(NOT_SOLVED))
        {
            for step in run.steps.iter_mut().skip(first) {
                if step.state == StepState::WaitingOtp {
                    step.end(
                        StepState::Skipped,
                        line.t,
                        line.msg.strip_prefix(NOT_SOLVED),
                    );
                }
            }
        }
        if host.is_some() {
            run.flows.push(f.id.clone());
        }
        if f.outcome.is_none() && f.start_t >= since {
            run.live = true;
        }
        if let Some(route) = route_of(&f.lines) {
            run.route = Some(route);
            run.route_kind = route_kind_of(&f.lines);
            run.source = source_of(&f.lines);
        }
        if let Some(fallback) = fallback_of(&f.lines) {
            run.fallback = Some(fallback);
        }
        if host.is_none()
            && trigger == RunTrigger::SignedIn
            && f.outcome.as_deref() == Some("ok")
            && run
                .steps
                .iter()
                .skip(first)
                .all(|step| step.state != StepState::WaitingOtp)
        {
            run.signed_in_at = end;
        }
    }
    for (f, count) in notified {
        let t = f.lines.last().map_or(f.start_t, |line| line.t);
        // Its pages' run started inside it: a later sync's run is not its.
        let Some(run) = runs
            .iter_mut()
            .find(|run| run.title == BACKGROUND_SYNC && (f.start_t..=t).contains(&run.start_t))
        else {
            continue;
        };
        let label = match count {
            "0" => NOTHING_NEW.to_string(),
            "1" => "1 change notified".to_string(),
            _ => format!("{count} changes notified"),
        };
        let mut step = MStep::new(&label, StepState::Done, t);
        step.end(StepState::Done, t, None);
        run.steps.push(step);
    }
    runs.into_iter().rev().map(MRun::freeze).collect()
}

/// An OTP step still waiting stays so only while the prompt is up (`pending`) in this process
/// (started from `since`); otherwise the code was never entered.
pub fn settle_otp(runs: &mut [Run], pending: bool, since: i64) {
    for run in runs.iter_mut() {
        let mut changed = false;
        for step in &mut run.steps {
            if step.state == StepState::WaitingOtp && (!pending || step.start_t < since) {
                step.state = StepState::Skipped;
                step.reason = Some("Not entered".into());
                changed = true;
            }
        }
        if changed {
            *run = run.clone().derive();
        }
    }
}

/// A flow's steps: its lines cut at each core span close; spans without VTOP work are left out.
fn steps_of(f: &Flow, since: i64) -> Vec<MStep> {
    let live = f.outcome.is_none() && f.start_t >= since;
    let mut out = Vec::new();
    let mut seg: Vec<&LogLine> = Vec::new();
    // The last local call (`cached_marks` before the sweep's `fetch_marks`): names a running step.
    let mut hint: Option<String> = None;
    for line in &f.lines {
        if line.src == "flow" {
            continue;
        }
        seg.push(line);
        if is_close(line) {
            flush(f, &seg, Some(line), live, &mut hint, &mut out);
            seg.clear();
        }
    }
    if !seg.is_empty() {
        flush(f, &seg, None, live, &mut hint, &mut out);
    }
    if !live {
        let end = f.lines.iter().rev().find(|line| ends_flow(line));
        let t = end.or(f.lines.last()).map_or(f.start_t, |line| line.t);
        for step in out
            .iter_mut()
            .filter(|step| step.state == StepState::Running)
        {
            match f.outcome.as_deref() {
                None => step.end(StepState::Skipped, t, Some("Interrupted")),
                Some("ok") => {
                    let cached = step.pages.is_empty() && step.label != SIGN_IN;
                    step.end(
                        if cached {
                            StepState::Cached
                        } else {
                            StepState::Done
                        },
                        t,
                        None,
                    );
                }
                Some("cancelled") => step.end(StepState::Skipped, t, Some("Stopped")),
                Some(outcome) => step.end(StepState::Failed, t, Some(reason_of(outcome))),
            }
        }
    }
    out
}

fn is_close(line: &LogLine) -> bool {
    line.src.starts_with("core.") && line.msg == "done" && line.outcome.is_some()
}

/// One core call's lines `seg` (closed by `close`, else in flight) as steps.
fn flush(
    f: &Flow,
    seg: &[&LogLine],
    close: Option<&LogLine>,
    live: bool,
    hint: &mut Option<String>,
    out: &mut Vec<MStep>,
) {
    // Closed, else still in flight (its `start` line, live flows only).
    let opened = || {
        seg.iter()
            .rev()
            .copied()
            .find(|line| live && line.src.starts_with("core.") && line.msg == "start")
    };
    let call = close
        .or_else(opened)
        .map(|line| line.src.strip_prefix("core.").unwrap_or(&line.src));
    let ui = seg
        .iter()
        .find(|line| {
            line.src.starts_with("ui.")
                && line
                    .field("state")
                    .is_some_and(|state| STARTS.contains(&state))
        })
        .map(|line| line.src.strip_prefix("ui.").unwrap_or(&line.src));
    // Restoring the saved session (core init) logs auth lines but asks VTOP nothing.
    let vtop = seg
        .iter()
        .any(|line| line.src == NET || (line.src == AUTH && line.msg.contains("login requested")))
        || call.is_some_and(|call| call.starts_with("fetch_") || call == "sign_in")
        || (close.is_none() && live && ui.is_some());
    match call {
        Some(call) if call.contains("forward") => {}
        _ if vtop => out.extend(segment(seg, call, &label_of(call, ui, hint.as_deref(), f))),
        Some(call) => *hint = Some(call.to_string()),
        None => {}
    }
}

/// Ends the step lines went to (`cur`, into `done`) for `next`.
fn open(done: &mut Vec<MStep>, cur: &mut MStep, next: MStep) {
    done.push(std::mem::replace(cur, next));
}

/// One core call's lines (its span close last, none while it runs) as steps.
fn segment(lines: &[&LogLine], call: Option<&str>, label: &str) -> Vec<MStep> {
    let page = label != SIGN_IN;
    let close = lines.last().copied().filter(|line| is_close(line));
    let first = lines.first().map_or(0, |line| line.t);
    let start = close
        .and_then(|close| close.ms.map(|ms| close.t - ms))
        .map_or(first, |start| start.min(first));
    let mut done = Vec::new();
    let mut cur = MStep::new(label, StepState::Running, start);
    for line in lines {
        let (m, t) = (line.msg.as_str(), line.t);
        let core = line.src.starts_with("core.");
        if core && m.starts_with("session expired, signing in again") {
            cur.end(StepState::Skipped, t, Some("Not signed in"));
            open(
                &mut done,
                &mut cur,
                MStep::new(SIGN_IN, StepState::Running, t),
            );
        } else if core && m.starts_with("session expired; the saved password was rejected") {
            cur.end(StepState::Skipped, t, Some("Not signed in"));
            open(
                &mut done,
                &mut cur,
                MStep::new(SIGN_IN, StepState::Running, t),
            );
            cur.end(StepState::Failed, t, Some("Password rejected"));
        } else if m == "attendance detail just fetched" {
            cur.cached = true;
        } else if core && m == "waiting for the otp" {
            // A re-login waits in Rust for the student's code (`otp.rs`), then the call goes on.
            if cur.state != StepState::WaitingOtp {
                if cur.state == StepState::Running {
                    cur.end(StepState::Skipped, t, Some("Not signed in"));
                }
                open(
                    &mut done,
                    &mut cur,
                    MStep::new(OTP, StepState::WaitingOtp, t),
                );
            }
        } else if core && m == "otp answered" && cur.state == StepState::WaitingOtp {
            cur.end(StepState::Done, t, None);
            open(
                &mut done,
                &mut cur,
                MStep::new(label, StepState::Running, t),
            );
        } else if line.src == QUEUE && m == "queued" {
            cur.reason = Some(WAITING.into());
        } else if line.src == QUEUE && m == "started" && cur.reason.as_deref() == Some(WAITING) {
            cur.reason = None;
        } else if line.src == AUTH {
            if m.contains("security OTP verification is required") {
                if cur.label == SIGN_IN {
                    cur.end(StepState::Done, t, None);
                } else {
                    cur.end(StepState::Skipped, t, Some("Not signed in"));
                }
                open(
                    &mut done,
                    &mut cur,
                    MStep::new(OTP, StepState::WaitingOtp, t),
                );
            } else if (m.contains("login completed successfully")
                || m.contains("restored session validation succeeded"))
                && cur.label == SIGN_IN
                && cur.state == StepState::Running
            {
                cur.end(StepState::Done, t, None);
                if call != Some("sign_in") {
                    open(
                        &mut done,
                        &mut cur,
                        MStep::new(label, StepState::Running, t),
                    );
                }
            } else if m.contains("invalid credentials") && cur.label == SIGN_IN {
                cur.end(StepState::Failed, t, Some("Password rejected"));
            } else if m.contains("captcha answer was rejected") {
                cur.retries += 1;
            }
        } else if line.src == NET
            && m.starts_with("response ")
            && let Some(hit) = hit_of(m)
        {
            cur.pages.push(hit);
        }
    }
    let Some(close) = close else {
        done.push(cur);
        return done;
    };
    match close.outcome.as_deref() {
        Some("ok") => {
            if cur.state == StepState::Running {
                let cached = page && (cur.cached || cur.pages.is_empty());
                cur.end(
                    if cached {
                        StepState::Cached
                    } else {
                        StepState::Done
                    },
                    close.t,
                    None,
                );
            }
        }
        Some("OtpRequired") => {
            if cur.state != StepState::WaitingOtp {
                if cur.state == StepState::Running {
                    cur.end(StepState::Skipped, close.t, Some("Not signed in"));
                }
                open(
                    &mut done,
                    &mut cur,
                    MStep::new(OTP, StepState::WaitingOtp, close.t),
                );
            }
        }
        outcome => {
            if cur.state == StepState::Running {
                cur.end(
                    StepState::Failed,
                    close.t,
                    Some(reason_of(outcome.unwrap_or_default())),
                );
            }
        }
    }
    done.push(cur);
    done
}

fn is_vitian_route_line(line: &LogLine) -> bool {
    line.msg == VITIAN_USED
        || (line.src == NET
            && line.msg.starts_with("response ")
            && line.msg.contains(VITIAN_HOST)
            && hit_of(&line.msg).is_some_and(|hit| hit.ok))
}

/// The route or backup source of the lines' last route/VITian event, in words.
pub fn route_of(lines: &[LogLine]) -> Option<String> {
    let line = lines
        .iter()
        .rev()
        .find(|line| line.msg == ROUTE_USED || is_vitian_route_line(line))?;
    if is_vitian_route_line(line) {
        Some(DataSource::Vitian.display_name().to_owned())
    } else {
        line.field("route").map(route_name)
    }
}

/// The typed VTOP [`Route`] of the lines' last route/VITian event; None when VITian answered last.
pub fn route_kind_of(lines: &[LogLine]) -> Option<Route> {
    let line = lines
        .iter()
        .rev()
        .find(|line| line.msg == ROUTE_USED || is_vitian_route_line(line))?;
    if is_vitian_route_line(line) {
        None
    } else {
        line.field("route").and_then(Route::parse_log)
    }
}

/// The typed [`DataSource`] of the lines' last route/VITian event.
pub fn source_of(lines: &[LogLine]) -> Option<DataSource> {
    let line = lines
        .iter()
        .rev()
        .find(|line| line.msg == ROUTE_USED || is_vitian_route_line(line))?;
    if is_vitian_route_line(line) {
        Some(DataSource::Vitian)
    } else if line.field("route").is_some() {
        Some(DataSource::Vtop)
    } else {
        None
    }
}

/// "Data saver failed — switched to Direct", "VTOP failed — switched to VITian",
/// "VTOP expired — used VITian", or "VITian expired — fell back to VTOP": the last fallback
/// event in `lines`.
pub fn fallback_of(lines: &[LogLine]) -> Option<String> {
    let at = lines.iter().rposition(|line| {
        line.msg.starts_with(ROUTE_FAILED)
            || line.msg == VITIAN_FROM_OUTAGE
            || line.msg == VITIAN_FROM_EXPIRED
            || line.msg == VITIAN_EXPIRED
    })?;
    let (event, after) = lines.get(at..)?.split_first()?;
    if event.msg == VITIAN_EXPIRED {
        return Some("VITian expired — fell back to VTOP".to_owned());
    }
    if event.msg == VITIAN_FROM_OUTAGE {
        return if after.iter().any(|line| line.msg == VITIAN_USED) {
            Some("VTOP failed — switched to VITian".to_owned())
        } else if after.iter().any(|line| line.msg == VITIAN_EXPIRED) {
            Some("VITian expired — fell back to VTOP".to_owned())
        } else {
            None
        };
    }
    if event.msg == VITIAN_FROM_EXPIRED {
        return if after.iter().any(|line| line.msg == VITIAN_USED) {
            Some("VTOP expired — used VITian".to_owned())
        } else if after.iter().any(|line| line.msg == VITIAN_EXPIRED) {
            Some("VITian expired — fell back to VTOP".to_owned())
        } else if after.iter().any(|line| line.msg == VITIAN_FAILED) {
            Some("VITian failed — fell back to VTOP".to_owned())
        } else {
            None
        };
    }
    let failed = route_name(event.field("route")?);
    let then = route_of(after).unwrap_or_else(|| Route::Direct.display_name().into());
    Some(format!("{failed} failed — switched to {then}"))
}

fn route_name(route: &str) -> String {
    Route::parse_log(route)
        .map(|parsed| parsed.display_name().to_owned())
        .unwrap_or_else(|| capitalized(route))
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// "response vtop.vitap.ac.in/vtop/processViewStudentAttendance 200 158ms" (a size may come before the ms).
fn hit_of(msg: &str) -> Option<PageHit> {
    let mut parts = msg.split(' ').skip(1);
    let url = parts.next()?.split('?').next().unwrap_or_default();
    let status = parts.next()?;
    let path = url.split_once('/').map_or(url, |(_, path)| path);
    let ms = parts
        .last()
        .and_then(|last| last.strip_suffix("ms"))
        .and_then(|ms| ms.parse().ok());
    Some(PageHit {
        name: vtop_page(path),
        ok: PageHit::is_ok_status(status),
        status: status.into(),
        ms,
    })
}

/// A VTOP path in words ("vtop/processViewTimeTable" → "Timetable"); unknown ones by their last part.
fn vtop_page(path: &str) -> String {
    let lower = path.to_lowercase();
    if let Some((_, name)) = VTOP_PAGES
        .iter()
        .find(|(key, _)| lower.contains(&key.to_lowercase()))
    {
        return (*name).into();
    }
    let last = path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or_default();
    if last.is_empty() {
        "VTOP".into()
    } else {
        last.into()
    }
}

// First match wins: "login/error" before "login".
const VTOP_PAGES: [(&str, &str); 50] = [
    ("open/page", "VTOP"),
    ("prelogin/setup", "Sign-in page"),
    ("login/error", "Sign-in error"),
    ("validateSecurityOtp", "OTP check"),
    ("resendSecurityOtp", "New OTP"),
    ("vtop/login", "Sign-in"),
    ("vtop/content", "Home"),
    ("processViewStudentAttendance", "Attendance"),
    ("processViewAttendanceDetail", "Class history"),
    ("processViewTimeTable", "Timetable"),
    ("StudentTimeTable", "Timetable page"),
    ("processViewCalendar", "Calendar"),
    ("getDateForSemesterPreview", "Calendar months"),
    ("getSlotIdForCoursePage", "Course slots"),
    ("getCourseForCoursePage", "Courses"),
    ("processViewStudentCourseDetail", "Course detail"),
    ("StudentCoursePage", "Course pages"),
    ("CoursePlanExcelDownload", "Course plan"),
    ("downloadPdf", "Course file"),
    ("doStudentMarkView", "Marks"),
    ("doSearchExamScheduleForStudent", "Exam schedule"),
    ("doStudentGradeView", "Grades"),
    ("getGradeViewDetails", "Grade details"),
    ("StudentGradeHistory", "Grade history"),
    ("getStudBioHistory", "Biometric"),
    ("StudentGeneralOuting", "Outings"),
    ("StudentWeekendOuting", "Weekend outings"),
    ("StudentVacationRequest", "Vacation requests"),
    ("saveVacationForm", "Vacation form"),
    ("deleteVacationInfo", "Vacation cancel"),
    ("saveGeneralOutingForm", "Outing form"),
    ("saveOutingForm", "Outing form"),
    ("deleteGeneralOutingInfo", "Outing cancel"),
    ("deleteBookingInfo", "Outing cancel"),
    ("downloadLeavePass", "Outing pass"),
    ("downloadOutingForm", "Outing pass"),
    ("StudentProfileAllView", "Profile"),
    ("viewProctorDetails", "Mentor"),
    ("viewMessagesSendByProctor", "Mentor messages"),
    ("login/vitian/appLogin", "VITian sign-in"),
    ("api/vitian/logOut", "VITian sign-out"),
    ("getSemesterList", "VITian semesters"),
    ("attendanceView", "VITian attendance"),
    ("acadAttendanceCalculator", "VITian class history"),
    ("allDayTimetable", "VITian timetable"),
    ("studentRegisteredCourse", "VITian courses"),
    ("activeSemMarkView", "VITian marks"),
    ("examScheduleView", "VITian exams"),
    ("proctorDetail", "VITian mentor"),
    ("proctorMessage", "VITian mentor messages"),
];

fn label_of(call: Option<&str>, ui: Option<&str>, hint: Option<&str>, f: &Flow) -> String {
    match (call, ui, hint.and_then(|hint| hint.strip_prefix("cached_"))) {
        (Some("sign_in"), ..) => SIGN_IN.into(),
        (Some(call), ..) => {
            let page = call.strip_prefix("fetch_").unwrap_or(call);
            page_label(page.strip_prefix("download_").unwrap_or(page))
        }
        (None, Some(ui), _) => page_label(ui),
        (None, None, Some(cached)) => page_label(cached),
        _ => title_of(f, &[]),
    }
}

fn title_of(f: &Flow, steps: &[MStep]) -> String {
    let name = f.name.as_str();
    match name {
        "login.sign_in" => SIGN_IN.into(),
        "sync.stale" => "Background refresh".into(),
        "sync.all" => "Fetch all".into(),
        _ if name.starts_with("sync.background") => BACKGROUND_SYNC.into(),
        _ if name.ends_with(".refresh") => {
            page_label(name.strip_suffix(".refresh").unwrap_or(name))
        }
        _ if name.ends_with(".calendar") => "Calendar".into(),
        _ if name.ends_with(".exams") => "Exams".into(),
        _ if name.ends_with(".histories") => "Class history".into(),
        _ => steps
            .iter()
            .find(|step| step.label != SIGN_IN && step.label != OTP)
            .map_or_else(
                || page_label(name.split('.').next().unwrap_or(name)),
                |step| step.label.clone(),
            ),
    }
}

fn trigger_of(f: &Flow) -> RunTrigger {
    let trigger = f
        .lines
        .iter()
        .filter(|line| line.src.starts_with("ui."))
        .find_map(|line| line.field("trigger"));
    let automatic = [".refresh", ".calendar", ".exams", ".histories"]
        .iter()
        .any(|end| f.name.ends_with(end));
    match (f.name.as_str(), trigger) {
        ("login.sign_in", _) => RunTrigger::SignedIn,
        ("sync.stale", _) => RunTrigger::Automatic,
        (name, _) if name.starts_with("sync.background") => RunTrigger::Automatic,
        (_, Some("pull" | "user" | "button")) => RunTrigger::Pulled,
        (_, Some("retry")) => RunTrigger::Retried,
        (_, Some("open" | "rejoin" | "choose" | "settings")) => RunTrigger::Opened,
        (_, Some("resume")) => RunTrigger::Returned,
        (_, Some("otp")) => RunTrigger::AfterOtp,
        (_, Some(_)) => RunTrigger::Automatic,
        _ if automatic => RunTrigger::Automatic,
        _ => RunTrigger::Tapped,
    }
}

/// A failure's kind (`CoreError`'s kind, or the Kotlin exception's class) in a few words.
fn reason_of(outcome: &str) -> &'static str {
    match outcome {
        "Offline" => "No internet",
        "VtopUnavailable" => "Can't reach VTOP",
        "InvalidCredentials" => "Password rejected",
        "NotSignedIn" => "Signed out",
        "OtpRejected" => "Code not accepted",
        "OtpRequired" => "Needs the OTP",
        "SemesterNeeded" => "No semester picked",
        "cancelled" => "Stopped",
        _ => "Something went wrong",
    }
}

fn page_label(id: &str) -> String {
    let known = match id {
        "attendance_detail" => "Class history",
        "course_page" | "coursepage" => "Course pages",
        "course_view" | "coursepage_course" => "Course",
        "grade_history" => "Grade history",
        "grade_details" => "Grade details",
        "biometric_range" => "Biometric",
        "general_outing" | "outing" => "Outings",
        "weekend_outing" => "Weekend outing",
        "vacation_outing" => "Vacation request",
        "semesters" => "Semesters",
        "vitian_connect" => "VITian backup",
        "vitian_submit_otp" | "vitian_resend_otp" => "VITian OTP",
        "vitian_disconnect" => "VITian disconnect",
        _ => return capitalized(&id.replace('_', " ")),
    };
    known.into()
}

#[cfg(test)]
mod tests;
