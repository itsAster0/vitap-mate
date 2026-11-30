//! The app's own log read back for the Inspector, Activity and the state dump: the lines of
//! `<cache>/logs/app.jsonl` and its roll-over `.1` (written by [`crate::obs`]), grouped into
//! flows, filtered, and turned into the student's runs ([`runs`]); finished runs outlive the
//! logs in `<cache>/activity.jsonl` ([`history`]).

pub(crate) mod history;
mod runs;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use serde_json::{Map, Value};

use runs::Run;

/// A line's level, lowest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, uniffi::Enum)]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    /// An unknown level reads as info.
    fn parse(text: &str) -> Self {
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
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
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
    fn parse(text: &str) -> Option<Self> {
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

    fn field(&self, key: &str) -> Option<&str> {
        self.fields.get(key).map(String::as_str)
    }

    /// At `min` or above and holding `text` (lowercase) in its message, src, flow or a field.
    fn matches(&self, min: LogLevel, text: &str) -> bool {
        let has = |value: &str| value.to_lowercase().contains(text);
        self.level >= min
            && (text.is_empty()
                || has(&self.msg)
                || has(&self.src)
                || self.flow.as_deref().is_some_and(has)
                || self.fields.values().any(|value| has(value)))
    }

    /// Kotlin's `flow()` start or end line.
    fn flow_event(&self) -> Option<&str> {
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
pub(crate) struct Flow {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) start_t: i64,
    /// None while it runs, or when the end line is missing.
    pub(crate) ms: Option<i64>,
    pub(crate) outcome: Option<String>,
    pub(crate) lines: Vec<LogLine>,
}

impl Flow {
    fn summary(&self) -> FlowSummary {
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

/// A flow as the Inspector lists it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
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
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FlowDetail {
    pub summary: FlowSummary,
    pub lines: Vec<LogLine>,
    /// "Direct", "Proxy", "Server" or "UDP": the flow's last route used.
    pub route: Option<String>,
    /// "Proxy failed → Direct" after a fallback.
    pub fallback: Option<String>,
}

/// Lines grouped by flow, newest first (by where each starts in the log, not its clock time,
/// which jumps when the phone's clock is changed). A flow's name comes from Kotlin's `flow()`
/// start line (`step`), else its first line's src; its ms and outcome from the end line.
pub(crate) fn group_flows<'a>(lines: impl IntoIterator<Item = &'a LogLine>) -> Vec<Flow> {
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

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The last `max` lines of the log files, read again only from where the last
/// [`LogView::poll`] stopped. A torn last line waits for the next poll; corrupt lines are
/// skipped.
#[derive(uniffi::Object)]
pub struct LogView {
    cache: PathBuf,
    max: usize,
    tail: Mutex<Tail>,
}

#[derive(Default)]
struct Tail {
    lines: VecDeque<LogLine>,
    /// How far into `app.jsonl` was read; None before the first poll.
    offset: Option<u64>,
    /// `app.jsonl.1`'s length and change time: a new one means the log rolled over.
    rolled: (u64, Option<SystemTime>),
    /// The saved history, read once.
    history: Option<Vec<Run>>,
}

impl LogView {
    pub(crate) fn open(cache: &Path, max: usize) -> Self {
        Self {
            cache: cache.to_path_buf(),
            max,
            tail: Mutex::default(),
        }
    }

    fn current(&self) -> PathBuf {
        self.cache.join("logs").join("app.jsonl")
    }

    fn lines(&self) -> Vec<LogLine> {
        locked(&self.tail).lines.iter().cloned().collect()
    }

    /// Runs in the lines, newest first ([`runs::runs_of`]).
    pub(crate) fn finished_runs(&self, since: i64) -> Vec<Run> {
        runs::runs_of(&group_flows(&self.lines()), since)
    }

    /// The lines from `offset` to the last whole line; moves `offset` past them.
    fn read_new(&self, offset: &mut u64) -> Vec<LogLine> {
        let mut bytes = Vec::new();
        let read = File::open(self.current()).and_then(|mut file| {
            if file.metadata()?.len() <= *offset {
                return Ok(());
            }
            file.seek(SeekFrom::Start(*offset))?;
            file.read_to_end(&mut bytes).map(drop)
        });
        if read.is_err() {
            return Vec::new();
        }
        let end = bytes
            .iter()
            .rposition(|&byte| byte == b'\n')
            .map_or(0, |at| at + 1);
        bytes.truncate(end);
        *offset += end as u64;
        last_lines(&bytes, self.max)
    }
}

/// The last `n` parsed lines of `bytes`, split on `\n` bytes so UTF-8 stays whole.
fn last_lines(bytes: &[u8], n: usize) -> Vec<LogLine> {
    let mut out: Vec<LogLine> = bytes
        .split(|&byte| byte == b'\n')
        .rev()
        .filter(|line| !line.is_empty())
        .filter_map(|line| LogLine::parse(&String::from_utf8_lossy(line)))
        .take(n)
        .collect();
    out.reverse();
    out
}

#[uniffi::export]
impl LogView {
    /// The last `max` lines of `<cache_dir>/logs`; nothing is read before [`LogView::poll`].
    #[uniffi::constructor]
    pub fn new(cache_dir: String, max: u32) -> Arc<Self> {
        Arc::new(Self::open(Path::new(&cache_dir), max as usize))
    }

    /// Reads what was appended; true when the lines changed.
    pub fn poll(&self) -> bool {
        let current = self.current();
        let rolled_path = current.with_extension("jsonl.1");
        let rolled =
            fs::metadata(&rolled_path).map_or((0, None), |meta| (meta.len(), meta.modified().ok()));
        let size = fs::metadata(&current).map_or(0, |meta| meta.len());
        let mut tail = locked(&self.tail);
        let mut offset = tail.offset.unwrap_or(0);
        if tail.offset.is_none_or(|read| size < read) || rolled != tail.rolled {
            offset = 0;
            let new = self.read_new(&mut offset);
            let mut lines = if new.len() < self.max {
                last_lines(
                    &fs::read(&rolled_path).unwrap_or_default(),
                    self.max - new.len(),
                )
            } else {
                Vec::new()
            };
            lines.extend(new);
            tail.lines = lines.into();
            tail.rolled = rolled;
            tail.offset = Some(offset);
            return true;
        }
        if size == offset {
            return false;
        }
        let new = self.read_new(&mut offset);
        tail.offset = Some(offset);
        let changed = !new.is_empty();
        tail.lines.extend(new);
        let over = tail.lines.len().saturating_sub(self.max);
        tail.lines.drain(..over);
        changed
    }

    /// Whether any line belongs to a flow.
    pub fn has_flows(&self) -> bool {
        locked(&self.tail)
            .lines
            .iter()
            .any(|line| line.flow.is_some())
    }

    /// Flows with a line at `min` or above holding `text` (any case), newest first.
    pub fn flows(&self, min: LogLevel, text: String) -> Vec<FlowSummary> {
        let text = text.to_lowercase();
        group_flows(&self.lines())
            .iter()
            .filter(|flow| flow.lines.iter().any(|line| line.matches(min, &text)))
            .map(Flow::summary)
            .collect()
    }

    /// Flow `id` with its lines at `min` or above; None when the lines hold none of it.
    pub fn flow(&self, id: String, min: LogLevel) -> Option<FlowDetail> {
        let lines: Vec<LogLine> = self
            .lines()
            .into_iter()
            .filter(|line| line.flow.as_deref() == Some(id.as_str()))
            .collect();
        let flow = group_flows(&lines).pop()?;
        Some(FlowDetail {
            summary: flow.summary(),
            route: runs::route_of(&flow.lines),
            fallback: runs::fallback_of(&flow.lines),
            lines: flow
                .lines
                .into_iter()
                .filter(|line| line.matches(min, ""))
                .collect(),
        })
    }

    /// The runs, newest first. `since` is when this process started: older flows without an end
    /// were cut off, and only runs from then on show unless `older`, which adds the saved
    /// history too. An OTP step still waits only while `otp_pending` (the prompt is up).
    pub fn runs(&self, since: i64, otp_pending: bool, older: bool) -> Vec<Run> {
        let mut runs = self.finished_runs(since);
        if !older {
            runs.retain(|run| run.start_t >= since);
        }
        runs::settle_otp(&mut runs, otp_pending, since);
        if older {
            let mut tail = locked(&self.tail);
            let saved = tail
                .history
                .get_or_insert_with(|| history::load(&self.cache));
            let shown: HashSet<&str> = runs.iter().map(|run| run.id.as_str()).collect();
            let older: Vec<Run> = saved
                .iter()
                .filter(|run| !shown.contains(run.id.as_str()))
                .cloned()
                .collect();
            runs.extend(older);
        }
        runs
    }
}
