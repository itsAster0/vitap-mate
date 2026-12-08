//! Finished runs kept after the log files roll over, one JSON object per line in
//! `<cache>/activity.jsonl`, oldest first, so "Show older" in Activity reaches back further than
//! the logs. [`activity_save`] adds the finished runs the logs hold that aren't saved yet (at
//! start and after a background sync); [`activity_trim`] drops the oldest lines.

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use super::{LogView, locked};
use crate::store::write_atomic;
use vmate_domain::policy::inspector_runs::{PageHit, Run, RunKind, RunStep, RunTrigger, StepState};

const FILE: &str = "activity.jsonl";
/// Upper bound on log lines scanned when archiving finished runs (app.jsonl + .1 hold ~2 MiB).
const MAX_SAVE_LOG_LINES: usize = 20_000;

/// Serialises the file's read-modify-writes.
static LOCK: Mutex<()> = Mutex::new(());

/// A saved run, in the format Kotlin's `ActivityHistory` wrote.
#[derive(Serialize, Deserialize)]
struct StoredRun {
    id: String,
    flows: Vec<String>,
    title: String,
    trigger: RunTrigger,
    t: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    route: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fallback: Option<String>,
    steps: Vec<StoredStep>,
}

#[derive(Serialize, Deserialize)]
struct StoredStep {
    label: String,
    state: StepState,
    t: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    end: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    pages: Vec<StoredHit>,
    #[serde(default = "one")]
    count: u32,
}

fn one() -> u32 {
    1
}

#[derive(Serialize, Deserialize)]
struct StoredHit {
    name: String,
    status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ms: Option<i64>,
}

impl From<&Run> for StoredRun {
    fn from(run: &Run) -> Self {
        Self {
            id: run.id.clone(),
            flows: run.flows.clone(),
            title: run.title.clone(),
            trigger: run.trigger,
            t: run.start_t,
            route: run.route.clone(),
            fallback: run.fallback.clone(),
            steps: run
                .steps
                .iter()
                .map(|step| StoredStep {
                    label: step.label.clone(),
                    state: step.state,
                    t: step.start_t,
                    end: step.end_t,
                    reason: step.reason.clone(),
                    pages: step
                        .pages
                        .iter()
                        .map(|hit| StoredHit {
                            name: hit.name.clone(),
                            status: hit.status.clone(),
                            ms: hit.ms,
                        })
                        .collect(),
                    count: step.count,
                })
                .collect(),
        }
    }
}

impl From<StoredRun> for Run {
    fn from(stored: StoredRun) -> Self {
        Self {
            id: stored.id,
            flows: stored.flows,
            title: stored.title,
            trigger: stored.trigger,
            start_t: stored.t,
            steps: stored
                .steps
                .into_iter()
                .map(|step| RunStep {
                    label: step.label,
                    state: step.state,
                    start_t: step.t,
                    end_t: step.end,
                    reason: step.reason,
                    pages: step
                        .pages
                        .into_iter()
                        .map(|hit| PageHit {
                            name: hit.name,
                            ok: PageHit::is_ok_status(&hit.status),
                            status: hit.status,
                            ms: hit.ms,
                        })
                        .collect(),
                    count: step.count,
                })
                .collect(),
            route: stored.route,
            route_kind: None,
            source: None,
            fallback: stored.fallback,
            live: false,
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

pub(super) fn encode(run: &Run) -> Option<String> {
    serde_json::to_string(&StoredRun::from(run)).ok()
}

pub(super) fn decode(line: &str) -> Option<Run> {
    serde_json::from_str::<StoredRun>(line).ok().map(Run::from)
}

fn path(cache: &Path) -> PathBuf {
    cache.join(FILE)
}

fn load_unlocked(cache: &Path) -> Vec<Run> {
    let text = fs::read_to_string(path(cache)).unwrap_or_default();
    text.lines().rev().filter_map(decode).collect()
}

/// Every saved run, newest first; unreadable lines are skipped.
pub(super) fn load(cache: &Path) -> Vec<Run> {
    let _lock = locked(&LOCK);
    load_unlocked(cache)
}

/// Saves the finished runs in `<cache_dir>/logs` that aren't saved yet, oldest first. `since`
/// is when this process started (flows before it without an end were cut off). Blocking.
pub fn activity_save(cache_dir: String, since: i64) {
    let cache = Path::new(&cache_dir);
    let view = LogView::open(cache, MAX_SAVE_LOG_LINES);
    view.poll();
    let candidates = view.finished_runs(since);
    let _lock = locked(&LOCK);
    // By id, not time: a run stamped while the phone's clock was ahead would hold back every later one.
    let saved: HashSet<String> = load_unlocked(cache).into_iter().map(|run| run.id).collect();
    let text: String = candidates
        .iter()
        .rev()
        .filter(|run| !run.running && !run.waiting && !saved.contains(&run.id))
        .filter_map(encode)
        .map(|line| line + "\n")
        .collect();
    if text.is_empty() {
        return;
    }
    let written = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path(cache))
        .and_then(|mut file| file.write_all(text.as_bytes()));
    match written {
        Ok(()) => info!(
            src = "activity",
            runs = text.lines().count(),
            bytes = activity_bytes(cache_dir),
            "history saved"
        ),
        Err(error) => warn!(src = "activity", %error, "history not saved"),
    }
}

/// How big the saved history is.
pub(crate) fn activity_bytes(cache_dir: String) -> u64 {
    fs::metadata(path(Path::new(&cache_dir))).map_or(0, |meta| meta.len())
}

/// Drops the oldest saved runs until the file is at most `max` bytes. Blocking.
pub(crate) fn activity_trim(cache_dir: String, max: u64) {
    let path = path(Path::new(&cache_dir));
    let _lock = locked(&LOCK);
    let Ok(text) = fs::read_to_string(&path) else {
        return;
    };
    let mut size = text.len() as u64;
    if size <= max {
        return;
    }
    let mut rest = text.as_str();
    while size > max {
        let Some((line, after)) = rest.split_once('\n') else {
            rest = "";
            break;
        };
        size -= line.len() as u64 + 1;
        rest = after;
    }
    if let Err(error) = write_atomic(&path, rest.as_bytes()) {
        warn!(src = "activity", %error, "history not trimmed");
    }
}
