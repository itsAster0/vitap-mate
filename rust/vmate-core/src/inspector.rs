//! The app's own log read back for the Inspector, Activity and the state dump: the lines of
//! `<cache>/logs/app.jsonl` and its roll-over `.1` (written by [`crate::obs`]), grouped into
//! flows, filtered, and turned into the student's runs (`vmate_domain::policy::inspector_runs`); finished runs outlive the
//! logs in `<cache>/activity.jsonl` ([`history`]).

pub(crate) mod history;
#[cfg(test)]
mod tests;

use std::collections::{HashSet, VecDeque};
#[cfg(not(target_arch = "wasm32"))]
use std::fs::{self, File};
#[cfg(not(target_arch = "wasm32"))]
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

#[cfg(not(target_arch = "wasm32"))]
use crate::store::fs::system_time_to_ms;
use vmate_domain::policy::inspector_runs::{
    FlowDetail, FlowFilter, FlowList, LineSource, LogLevel, LogLine, Run, flow_detail, group_flows,
    list_flows, runs_of, settle_otp,
};

fn locked<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The last `max` lines of the log files, read again only from where the last
/// [`LogView::poll`] stopped. A torn last line waits for the next poll; corrupt lines are
/// skipped.
pub struct LogView {
    cache: PathBuf,
    max: usize,
    tail: Mutex<Tail>,
}

#[derive(Default)]
struct Tail {
    lines: VecDeque<LogLine>,
    /// How far into `app.jsonl` was read; None before the first poll.
    #[cfg(not(target_arch = "wasm32"))]
    offset: Option<u64>,
    /// `app.jsonl.1`'s length and change time (unix ms): a new one means the log rolled over.
    #[cfg(not(target_arch = "wasm32"))]
    rolled: (u64, Option<i64>),
    /// Last seen sequence from [`crate::obs::ring_snapshot_if_changed`] on `wasm32`.
    #[cfg(target_arch = "wasm32")]
    ring_seq: u64,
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

    #[cfg(not(target_arch = "wasm32"))]
    fn current(&self) -> PathBuf {
        self.cache.join("logs").join("app.jsonl")
    }

    fn lines(&self) -> Vec<LogLine> {
        locked(&self.tail).lines.iter().cloned().collect()
    }

    /// Runs in the lines, newest first ([`runs::runs_of`]).
    pub(crate) fn finished_runs(&self, since: i64) -> Vec<Run> {
        runs_of(&group_flows(&self.lines()), since)
    }

    /// The lines from `offset` to the last whole line; moves `offset` past them.
    #[cfg(not(target_arch = "wasm32"))]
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
        *offset = offset.saturating_add(end as u64);
        last_lines(&bytes, self.max)
    }
}

/// The last `n` parsed lines of `bytes`, split on `\n` bytes so UTF-8 stays whole.
#[cfg(not(target_arch = "wasm32"))]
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

impl LogView {
    /// The last `max` lines of `<cache_dir>/logs`; nothing is read before [`LogView::poll`].
    pub fn new(cache_dir: String, max: u32) -> Arc<Self> {
        Arc::new(Self::open(Path::new(&cache_dir), max as usize))
    }

    /// Reads what was appended; true when the lines changed.
    pub fn poll(&self) -> bool {
        #[cfg(target_arch = "wasm32")]
        {
            let mut tail = locked(&self.tail);
            let Some((seq, raw)) = crate::obs::ring_snapshot_if_changed(tail.ring_seq) else {
                return false;
            };
            let mut parsed: Vec<LogLine> = raw
                .iter()
                .rev()
                .filter_map(|line| LogLine::parse(String::from_utf8_lossy(line).trim()))
                .take(self.max)
                .collect();
            parsed.reverse();
            tail.lines = parsed.into();
            tail.ring_seq = seq;
            true
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let current = self.current();
            let rolled_path = current.with_extension("jsonl.1");
            let rolled = fs::metadata(&rolled_path).map_or((0, None), |meta| {
                (meta.len(), meta.modified().ok().and_then(system_time_to_ms))
            });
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
    }

    /// Flows with a line at `min` or above holding `text` (any case), then `filter`, newest
    /// first. `since` is when this process started: older flows without an end were cut off.
    pub fn flows(&self, min: LogLevel, text: String, filter: FlowFilter, since: i64) -> FlowList {
        list_flows(
            &group_flows(&self.lines()),
            min,
            &text.to_lowercase(),
            filter,
            since,
        )
    }

    /// Flow `id` with its lines at `min` or above holding `text` (any case) from `source`; None
    /// when the lines hold none of it.
    pub fn flow(
        &self,
        id: String,
        min: LogLevel,
        text: String,
        source: LineSource,
        since: i64,
    ) -> Option<FlowDetail> {
        let lines: Vec<LogLine> = self
            .lines()
            .into_iter()
            .filter(|line| line.flow.as_deref() == Some(id.as_str()))
            .collect();
        let flow = group_flows(&lines).pop()?;
        Some(flow_detail(flow, min, &text.to_lowercase(), source, since))
    }

    /// The runs, newest first. `since` is when this process started: older flows without an end
    /// were cut off, and only runs from then on show unless `older`, which adds the saved
    /// history too. An OTP step still waits only while `otp_pending` (the prompt is up).
    pub fn runs(&self, since: i64, otp_pending: bool, older: bool) -> Vec<Run> {
        let mut runs = self.finished_runs(since);
        if !older {
            runs.retain(|run| run.start_t >= since);
        }
        settle_otp(&mut runs, otp_pending, since);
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
