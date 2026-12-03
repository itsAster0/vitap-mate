//! The app's VTOP work as the student lives it: pure log parsing, flow grouping, and run
//! reconstruction (each run as a short chain of steps, e.g. "Timetable", "Sign in → OTP →
//! Timetable" or "Timetable (not signed in) → Sign in → OTP → Timetable").

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Flow-ending `ev` field values on `src == "flow"` lines.
pub const ENDS: [&str; 3] = ["done", "failed", "cancelled"];

/// A line's level, lowest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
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

/// One line: `t` epoch ms, `src`, `msg`, the optional `flow`, `regno`, `ms` (a span's close or
/// a flow's end) and `outcome` (`ok` or an error kind); every other field, as text, in `fields`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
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

/// A flow as the Inspector lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct FlowSummary {
    pub id: String,
    pub name: String,
    pub start_t: i64,
    /// None while it runs, or when its end line is missing.
    pub ms: Option<i64>,
    pub outcome: Option<String>,
    /// How many lines it logged.
    pub lines: u32,
    /// "src: msg" of its last warning or error.
    pub last_warning: Option<String>,
}

/// One flow's lines at the asked level, and how VTOP's answers came.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct FlowDetail {
    pub summary: FlowSummary,
    pub lines: Vec<LogLine>,
    /// "Direct", "Proxy", "Server" or "UDP": the flow's last route used.
    pub route: Option<String>,
    /// "Proxy failed → Direct" after a fallback.
    pub fallback: Option<String>,
}

/// One flow: its lines in order, and what its first and end lines say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flow {
    pub id: String,
    pub name: String,
    pub start_t: i64,
    /// None while it runs, or when the end line is missing.
    pub ms: Option<i64>,
    pub outcome: Option<String>,
    pub lines: Vec<LogLine>,
}

impl Flow {
    pub fn summary(&self) -> FlowSummary {
        let warning = self
            .lines
            .iter()
            .rev()
            .find(|line| line.level >= LogLevel::Warn);
        FlowSummary {
            id: self.id.clone(),
            name: self.name.clone(),
            start_t: self.start_t,
            ms: self.ms,
            outcome: self.outcome.clone(),
            lines: self.lines.len() as u32,
            last_warning: warning.map(|line| format!("{}: {}", line.src, line.msg)),
        }
    }
}

/// Lines grouped by flow, newest first (by where each starts in the log, not its clock time,
/// which jumps when the phone's clock is changed).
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
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum StepState {
    Done,
    Running,
    WaitingOtp,
    Failed,
    Skipped,
    Cached,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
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

/// One VTOP response: its page in words ("Attendance"), HTTP status and ms.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PageHit {
    pub name: String,
    pub status: String,
    pub ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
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
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct Run {
    /// The first flow's id (for the Inspector).
    pub id: String,
    pub flows: Vec<String>,
    pub title: String,
    pub trigger: RunTrigger,
    pub start_t: i64,
    pub steps: Vec<RunStep>,
    /// How VTOP's answers came: "Direct", "Proxy", "Server" or "UDP"; None before any did.
    pub route: Option<String>,
    /// "Proxy failed → Direct" when a route failed and the run fell back.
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
}

impl Run {
    /// Sets `running`, `waiting`, `failed` and `end_t` from the steps.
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
        self
    }
}

const OTP_WINDOW_MS: i64 = 15 * 60_000;
const FOLLOW_OTP_MS: i64 = 120_000;
const FOLLOW_SIGN_IN_MS: i64 = 20_000;
const SIGN_IN: &str = "Sign in";
const BACKGROUND_SYNC: &str = "Background sync";
const OTP: &str = "OTP";
const NOT_SOLVED: &str = "otp not solved: ";
const NET: &str = "rust.network";
const AUTH: &str = "rust.auth";
const QUEUE: &str = "fetch.queue";
/// A running step's note while its page waits for a lane.
pub const WAITING: &str = "Waiting for a free lane";
const SERVER_ROUTES: [&str; 2] = ["server", "udp"];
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
            fallback: self.fallback,
            live: self.live,
            running: false,
            waiting: false,
            failed: false,
            end_t: None,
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
        if name.ends_with(".submit_otp") {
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
        if name.ends_with(".resend_otp") {
            if f.outcome.as_deref() == Some("ok") {
                for step in waiting_at(&mut runs, f.start_t) {
                    step.reason = Some("New code sent".into());
                }
            }
            continue;
        }
        if name == "otp.cancel" || name.ends_with(".cancel_otp") {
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
        let Some(run) = runs
            .iter_mut()
            .rev()
            .find(|run| run.title == BACKGROUND_SYNC && run.start_t >= f.start_t)
        else {
            continue;
        };
        let t = f.lines.last().map_or(f.start_t, |line| line.t);
        let label = match count {
            "0" => "Nothing new".to_string(),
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
    let mut udp_ms: Option<i64> = None;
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
        } else if line.src == NET && m.starts_with("response ") {
            if let Some(hit) = hit_of(m) {
                cur.pages.push(hit);
            }
        } else if m == "udp fetch" {
            udp_ms = line.ms;
        } else if m == "route used"
            && let Some(route) = line
                .field("route")
                .filter(|route| SERVER_ROUTES.contains(&route.to_lowercase().as_str()))
        {
            let ms = udp_ms.unwrap_or(t - cur.start_t);
            cur.pages.push(PageHit {
                name: route_name(route),
                status: "200".into(),
                ms: Some(ms),
            });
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

/// The route of the lines' last `route used` line, in words.
pub fn route_of(lines: &[LogLine]) -> Option<String> {
    lines
        .iter()
        .rev()
        .find(|line| line.msg == "route used")?
        .field("route")
        .map(route_name)
}

/// "Proxy failed → Direct": the last failed route and the one used after it.
pub fn fallback_of(lines: &[LogLine]) -> Option<String> {
    let at = lines
        .iter()
        .rposition(|line| line.msg.starts_with("route failed"))?;
    let (failed, after) = lines.get(at..)?.split_first()?;
    let failed = route_name(failed.field("route")?);
    let then = route_of(after).unwrap_or_else(|| "Direct".into());
    Some(format!("{failed} failed → {then}"))
}

fn route_name(route: &str) -> String {
    if route.eq_ignore_ascii_case("udp") {
        return "UDP".into();
    }
    capitalized(route)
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
const VTOP_PAGES: [(&str, &str); 36] = [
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
    ("saveGeneralOutingForm", "Outing form"),
    ("saveOutingForm", "Outing form"),
    ("deleteGeneralOutingInfo", "Outing cancel"),
    ("deleteBookingInfo", "Outing cancel"),
    ("downloadLeavePass", "Outing pass"),
    ("downloadOutingForm", "Outing pass"),
    ("StudentProfileAllView", "Profile"),
    ("viewProctorDetails", "Mentor"),
    ("viewMessagesSendByProctor", "Mentor messages"),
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
        "VtopUnavailable" => "VTOP is down",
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
        "semesters" => "Semesters",
        _ => return capitalized(&id.replace('_', " ")),
    };
    known.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Vec<LogLine> {
        text.lines()
            .filter_map(|line| LogLine::parse(line.trim()))
            .collect()
    }

    fn runs(text: &str, since: i64) -> Vec<Run> {
        runs_of(&group_flows(&parse(text)), since)
    }

    fn chain(run: &Run) -> String {
        let steps: Vec<String> = run
            .steps
            .iter()
            .map(|step| {
                let reason = step
                    .reason
                    .as_ref()
                    .map(|reason| format!(" ({reason})"))
                    .unwrap_or_default();
                format!("{}{reason} {:?}", step.label, step.state)
            })
            .collect();
        steps.join(" → ")
    }

    const SAMPLE: &str = r#"
        {"ev":"start","flow":"e6995947","l":"info","msg":"core_init start","src":"flow","step":"core_init","t":1793868775720}
        {"flow":"e6995947","l":"info","ms":0,"msg":"done","outcome":"ok","src":"core.new","t":1793868775727}
        {"ev":"done","flow":"e6995947","l":"info","ms":"10","msg":"core_init done","src":"flow","step":"core_init","t":1793868775728,"outcome":"ok"}
        {"l":"info","msg":"tab timetable","src":"ui.shell","t":1793868776070}
        {"ev":"start","flow":"aa","l":"info","msg":"attendance.refresh start","src":"flow","step":"attendance.refresh","t":1793868777000}
        {"flow":"aa","l":"warn","ms":812,"msg":"done","outcome":"Offline","error":"no route to host","src":"core.fetch_attendance","t":1793868777812,"regno":"23BCE1234"}
        {"ev":"failed","flow":"aa","l":"warn","ms":"815","msg":"attendance.refresh failed: Offline","src":"flow","step":"attendance.refresh","t":1793868777815,"outcome":"Offline"}
        {"ev":"start","flow":"bb","l":"info","msg":"timetable.refresh start","src":"flow","step":"timetable.refresh","t":1793868779000}
    "#;

    #[test]
    fn parses_fields_and_keeps_the_rest() {
        let line = LogLine::parse(
            r#"{"flow":"aa","l":"warn","ms":812,"msg":"done \"q\" é\n","outcome":"Offline","src":"core.x","t":5,"regno":"23BCE1234","ok":true,"n":null,"nested":{"a":[1,"}"]}}"#,
        )
        .unwrap();
        assert_eq!(
            (line.t, line.level, line.src.as_str(), line.msg.as_str()),
            (5, LogLevel::Warn, "core.x", "done \"q\" é\n")
        );
        assert_eq!(
            (
                line.flow.as_deref(),
                line.regno.as_deref(),
                line.ms,
                line.outcome.as_deref()
            ),
            (Some("aa"), Some("23BCE1234"), Some(812), Some("Offline"))
        );
        let fields: HashMap<String, String> = [("ok", "true"), ("nested", r#"{"a":[1,"}"]}"#)]
            .map(|(k, v)| (k.into(), v.into()))
            .into();
        assert_eq!(line.fields, fields);
        assert!(LogLine::parse(r#"{"t":1,"msg":"torn"#).is_none());
    }

    #[test]
    fn groups_flows_newest_first() {
        let lines = parse(SAMPLE);
        let flows: Vec<FlowSummary> = group_flows(&lines).iter().map(Flow::summary).collect();
        let ids: Vec<&str> = flows.iter().map(|flow| flow.id.as_str()).collect();
        assert_eq!(ids, ["bb", "aa", "e6995947"]);
        let [running, failed, init] = &flows[..] else {
            panic!()
        };
        assert_eq!(
            (
                running.name.as_str(),
                running.ms,
                running.outcome.as_deref()
            ),
            ("timetable.refresh", None, None)
        );
        assert_eq!(
            (
                failed.name.as_str(),
                failed.ms,
                failed.outcome.as_deref(),
                failed.lines
            ),
            ("attendance.refresh", Some(815), Some("Offline"), 3)
        );
        assert_eq!(
            failed.last_warning.as_deref(),
            Some("flow: attendance.refresh failed: Offline")
        );
        assert_eq!(
            (
                init.name.as_str(),
                init.ms,
                init.outcome.as_deref(),
                init.start_t
            ),
            ("core_init", Some(10), Some("ok"), 1793868775720)
        );
    }

    #[test]
    fn route_fallback_and_a_udp_hit() {
        let list = runs(
            r#"
            {"ev":"start","flow":"a1","msg":"semesters.refresh start","src":"flow","step":"semesters.refresh","t":1000}
            {"flow":"a1","l":"warn","msg":"route failed; skipped for 5 min","route":"Proxy","src":"rust.route","t":1010}
            {"flow":"a1","ms":543,"msg":"udp fetch","src":"core.fetch_semesters","t":1545}
            {"flow":"a1","msg":"route used","route":"Udp","src":"core.fetch_semesters","t":1545}
            {"flow":"a1","ms":544,"msg":"done","outcome":"ok","src":"core.fetch_semesters","t":1546}
            {"ev":"done","flow":"a1","msg":"semesters.refresh done","outcome":"ok","src":"flow","step":"semesters.refresh","t":1561}
            "#,
            0,
        );
        let [run] = &list[..] else { panic!("{list:?}") };
        assert_eq!(
            (run.route.as_deref(), run.fallback.as_deref()),
            (Some("UDP"), Some("Proxy failed → UDP"))
        );
        let step = &run.steps[0];
        assert_eq!((step.start_t, step.end_t), (1002, Some(1546)));
        assert_eq!(
            step.pages,
            [PageHit {
                name: "UDP".into(),
                status: "200".into(),
                ms: Some(543),
            }]
        );
    }

    #[test]
    fn expired_session_signs_in_waits_for_the_otp_then_fetches() {
        let list = runs(
            r#"
            {"ev":"start","flow":"a","msg":"timetable.refresh start","src":"flow","step":"timetable.refresh","t":1000}
            {"flow":"a","msg":"refreshing","src":"ui.timetable","state":"refreshing","t":1001,"trigger":"open"}
            {"flow":"a","msg":"session expired, signing in again","src":"core.fetch_timetable","t":1100}
            {"flow":"a","msg":"auth.flow#1 start login requested","src":"rust.auth","t":1101}
            {"flow":"a","msg":"auth.flow#1 captcha captcha answer was rejected, retrying login","src":"rust.auth","t":1500}
            {"flow":"a","msg":"response vtop.vitap.ac.in/vtop/login 200 108ms","src":"rust.network","t":1600}
            {"flow":"a","msg":"auth.flow#1 otp security OTP verification is required","src":"rust.auth","t":2000}
            {"flow":"a","ms":1000,"msg":"done","outcome":"OtpRequired","src":"core.fetch_timetable","t":2001}
            {"ev":"failed","flow":"a","msg":"timetable.refresh failed: OtpRequired","outcome":"OtpRequired","src":"flow","step":"timetable.refresh","t":2002}
            {"ev":"start","flow":"b","msg":"fetch_otp.submit_otp start","src":"flow","step":"fetch_otp.submit_otp","t":9000}
            {"flow":"b","ms":500,"msg":"done","outcome":"ok","src":"core.submit_otp","t":9500}
            {"ev":"done","flow":"b","msg":"fetch_otp.submit_otp done","outcome":"ok","src":"flow","step":"fetch_otp.submit_otp","t":9501}
            {"ev":"start","flow":"c","msg":"timetable.refresh start","src":"flow","step":"timetable.refresh","t":9600}
            {"flow":"c","msg":"refreshing","src":"ui.timetable","state":"refreshing","t":9601,"trigger":"otp"}
            {"flow":"c","msg":"response vtop.vitap.ac.in/vtop/processViewTimeTable 200 90ms","src":"rust.network","t":9700}
            {"flow":"c","ms":100,"msg":"done","outcome":"ok","src":"core.fetch_timetable","t":9701}
            {"ev":"done","flow":"c","msg":"timetable.refresh done","outcome":"ok","src":"flow","step":"timetable.refresh","t":9702}
            "#,
            0,
        );
        let [run] = &list[..] else { panic!("{list:?}") };
        assert_eq!(run.flows, ["a", "c"]);
        assert_eq!(run.trigger, RunTrigger::Opened);
        assert_eq!(
            chain(run),
            "Timetable (Not signed in) Skipped → Sign in (2 tries) Done → OTP Done → Timetable Done"
        );
    }

    #[test]
    fn an_otp_step_waits_until_cancelled_or_the_prompt_is_gone() {
        let text = r#"
            {"ev":"start","flow":"a","msg":"marks.refresh start","src":"flow","step":"marks.refresh","t":1000}
            {"flow":"a","ms":1,"msg":"done","outcome":"OtpRequired","src":"core.fetch_marks","t":1001}
            {"ev":"failed","flow":"a","msg":"marks.refresh failed","outcome":"OtpRequired","src":"flow","step":"marks.refresh","t":1002}
        "#;
        let mut list = runs(text, 0);
        assert!(list[0].waiting);
        assert_eq!(
            chain(&list[0]),
            "Marks (Not signed in) Skipped → OTP WaitingOtp"
        );
        settle_otp(&mut list, true, 0);
        assert!(list[0].waiting);
        settle_otp(&mut list, false, 0);
        assert_eq!(
            chain(&list[0]),
            "Marks (Not signed in) Skipped → OTP (Not entered) Skipped"
        );
        assert!(!list[0].waiting);
        let cancelled = runs(
            &(text.to_string()
                + r#"
            {"ev":"start","flow":"b","msg":"otp.cancel start","src":"flow","step":"otp.cancel","t":3000}
            {"ev":"done","flow":"b","msg":"otp.cancel done","outcome":"ok","src":"flow","step":"otp.cancel","t":3001}
            "#),
            0,
        );
        assert_eq!(
            chain(&cancelled[0]),
            "Marks (Not signed in) Skipped → OTP (Cancelled) Skipped"
        );
    }

    #[test]
    fn sweep_failures_local_calls_and_cut_off_flows() {
        let list = runs(
            r#"
            {"ev":"start","flow":"s","msg":"sync.stale start","src":"flow","step":"sync.stale","t":1000}
            {"flow":"s","ms":0,"msg":"done","outcome":"ok","src":"core.cached_attendance","t":1001}
            {"flow":"s","msg":"response vtop.vitap.ac.in/vtop/processViewStudentAttendance 200 100ms","src":"rust.network","t":1100}
            {"flow":"s","ms":100,"msg":"done","outcome":"ok","src":"core.fetch_attendance","t":1101}
            {"flow":"s","ms":0,"msg":"done","outcome":"ok","src":"core.cached_marks","t":1102}
            {"flow":"s","msg":"request get_marks.send POST https://vtop.vitap.ac.in/vtop/x","src":"rust.network","t":1103}
            {"flow":"s","ms":30,"msg":"done","outcome":"Offline","src":"core.fetch_marks","t":1133}
            {"ev":"failed","flow":"s","msg":"sync.stale failed","outcome":"Stop","src":"flow","step":"sync.stale","t":1134}
            {"ev":"start","flow":"u","msg":"attendance.filter start","src":"flow","step":"attendance.filter","t":1200}
            {"ev":"done","flow":"u","msg":"attendance.filter done","outcome":"ok","src":"flow","step":"attendance.filter","t":1201}
            {"ev":"start","flow":"k","msg":"exams.refresh start","src":"flow","step":"exams.refresh","t":1300}
            {"flow":"k","msg":"fetching","src":"ui.exams","state":"fetching","t":1301,"trigger":"stale"}
            {"flow":"k","msg":"request get_exams.send POST https://vtop.vitap.ac.in/vtop/y","src":"rust.network","t":1302}
            "#,
            5000,
        );
        let [cut, sweep] = &list[..] else {
            panic!("{list:?}")
        };
        assert_eq!(chain(cut), "Exams (Interrupted) Skipped");
        assert!(!cut.running);
        assert_eq!(
            (sweep.title.as_str(), sweep.trigger),
            ("Background refresh", RunTrigger::Automatic)
        );
        assert_eq!(chain(sweep), "Attendance Done → Marks (No internet) Failed");
        assert!(sweep.failed);
    }

    #[test]
    fn background_sync_skipped_or_notified() {
        let list = runs(
            r#"
            {"ev":"start","flow":"s1","msg":"sync.background start","src":"flow","step":"sync.background","t":1000}
            {"flow":"s1","msg":"skipped: OTP auto-fill isn't set up","src":"sync","t":1001}
            {"ev":"done","flow":"s1","ms":"2","msg":"sync.background done","outcome":"ok","src":"flow","step":"sync.background","t":1002}
            {"ev":"start","flow":"s2","msg":"sync.background start","src":"flow","step":"sync.background","t":2000}
            {"ev":"start","flow":"p2","msg":"sync.background.pages start","src":"flow","step":"sync.background.pages","t":2001}
            {"flow":"p2","msg":"response vtop.vitap.ac.in/vtop/processViewStudentAttendance 200 90ms","src":"rust.network","t":2100}
            {"flow":"p2","ms":100,"msg":"done","outcome":"ok","src":"core.fetch_attendance","t":2105}
            {"ev":"done","flow":"p2","ms":"110","msg":"sync.background.pages done","outcome":"ok","src":"flow","step":"sync.background.pages","t":2110}
            {"flow":"s2","msg":"background done","notified":"2","src":"sync","t":2200}
            {"ev":"done","flow":"s2","ms":"201","msg":"sync.background done","outcome":"ok","src":"flow","step":"sync.background","t":2201}
            "#,
            0,
        );
        let chains: Vec<String> = list.iter().map(chain).collect();
        assert_eq!(
            chains,
            [
                "Attendance Done → 2 changes notified Done",
                "Background sync (OTP auto-fill isn't set up) Skipped"
            ]
        );
    }

    #[test]
    fn a_queued_page_waits_until_its_lane_starts() {
        let waiting = r#"
            {"ev":"start","flow":"q","msg":"marks.refresh start","src":"flow","step":"marks.refresh","t":1000}
            {"flow":"q","msg":"refreshing","src":"ui.marks","state":"refreshing","t":1001,"trigger":"open"}
            {"flow":"q","msg":"queued","page":"marks","src":"fetch.queue","t":1002}
        "#;
        let run = &runs(waiting, 0)[0];
        assert!(run.running);
        assert_eq!(chain(run), format!("Marks ({WAITING}) Running"));
        let started = waiting.to_string()
            + r#"{"flow":"q","msg":"started","page":"marks","src":"fetch.queue","t":3000}"#;
        assert_eq!(chain(&runs(&started, 0)[0]), "Marks Running");
    }
}
