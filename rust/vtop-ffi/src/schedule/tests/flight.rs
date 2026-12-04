//! Flight runs on the executor; the clock is the test's and log lines are collected.

use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use smol::future::block_on;

use super::{ap1, ap2};
use crate::runtime::{ManualClock, Runtime};
use crate::schedule::flight::{Flight, FlightError, Run, RunOpts};
use vmate_domain::policy::page_state::PageId;
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::queue::RunKey;
use vmate_domain::policy::queue::{QueueConfig, RunSource};

/// Kotlin's tunable defaults: 60 s queue drop, 4 s slow fetch; lanes set per test.
struct Lab {
    flight: Flight,
    clock: ManualClock,
    lanes: Arc<AtomicI32>,
    logged: Arc<Mutex<Vec<String>>>,
}

fn lab() -> Lab {
    let clock = ManualClock::default();
    clock.advance(1_000);
    let lanes = Arc::new(AtomicI32::new(2));
    let logged = Arc::new(Mutex::new(Vec::new()));
    let flight = Flight::new(
        Arc::new(Runtime::new(Arc::new(clock.clone()))),
        Arc::new({
            let lanes = lanes.clone();
            move || QueueConfig {
                fetch_lanes: lanes.load(Ordering::SeqCst),
                ..QueueConfig::DEFAULT
            }
        }),
        Arc::new({
            let logged = logged.clone();
            move |msg, _flow, fields| {
                let page = fields
                    .iter()
                    .find(|(key, _)| *key == "page")
                    .map_or("null", |(_, value)| value.as_str());
                logged.lock().unwrap().push(format!("{msg} {page}"));
            }
        }),
    );
    Lab {
        flight,
        clock,
        lanes,
        logged,
    }
}

impl Lab {
    fn logged(&self, line: &str) -> bool {
        self.logged.lock().unwrap().iter().any(|l| l == line)
    }

    fn lines_starting(&self, start: &str) -> usize {
        self.logged
            .lock()
            .unwrap()
            .iter()
            .filter(|l| l.starts_with(start))
            .count()
    }

    /// A run that holds its lane until `gate` closes; gives its key's page id.
    fn hold(&self, key: RunKey, gate: &Gate, opts: RunOpts) -> Run<String> {
        let wait = gate.wait.clone();
        let page = key.page().to_owned();
        let flow = format!("f.{key}");
        self.flight.start(key, &flow, opts, async move {
            // Closed is the signal.
            wait.recv().await.ok();
            Ok(page)
        })
    }
}

/// Opens once, for every run waiting on it.
struct Gate {
    open: smol::channel::Sender<()>,
    wait: smol::channel::Receiver<()>,
}

impl Gate {
    fn new() -> Self {
        let (open, wait) = smol::channel::bounded(1);
        Self { open, wait }
    }

    fn opened() -> Self {
        let gate = Self::new();
        gate.open();
        gate
    }

    fn open(&self) {
        self.open.close();
    }
}

const AUTO: RunOpts = RunOpts {
    source: RunSource::Screen,
    user: false,
    has_cache: true,
    priority: None,
};

/// Whether `key`'s run holds a lane. (Polling `Run::started` races the run's own poll of it.)
fn started(lab: &Lab, key: &RunKey) -> bool {
    lab.flight.running_pages().iter().any(|p| p == key.page())
}

#[test]
fn a_caller_leaving_does_not_cancel_the_run_and_the_next_one_joins_it() {
    let lab = lab();
    let gate = Gate::new();
    let runs = Arc::new(AtomicUsize::new(0));
    let work = |gate: &Gate| {
        let (wait, runs) = (gate.wait.clone(), runs.clone());
        async move {
            runs.fetch_add(1, Ordering::SeqCst);
            wait.recv().await.ok();
            Ok("fresh".to_owned())
        }
    };
    // The tab that started the fetch goes away while it runs.
    let first = lab.flight.start(
        ap1(PageId::Attendance),
        "f1",
        RunOpts::default(),
        work(&gate),
    );
    assert!(!first.joined);
    drop(first);
    // Shown again: it joins the same run, named by the flow that runs it.
    let again = lab.flight.start(
        ap1(PageId::Attendance),
        "f2",
        RunOpts::default(),
        work(&gate),
    );
    assert!(again.joined);
    assert_eq!(again.flow, "f1");
    // Another semester or page is its own run.
    let other = lab
        .flight
        .start(ap2(PageId::Attendance), "f3", RunOpts::default(), async {
            Ok("other".to_owned())
        });
    assert!(!other.joined);

    gate.open();
    assert_eq!(block_on(again.result), Ok("fresh".into()));
    assert_eq!(block_on(other.result), Ok("other".into()));
    assert_eq!(runs.load(Ordering::SeqCst), 1);

    // Done: the next start runs again.
    let next = lab.flight.start(
        ap1(PageId::Attendance),
        "f4",
        RunOpts::default(),
        work(&gate),
    );
    assert!(!next.joined);
    block_on(next.result).unwrap();
    assert_eq!(runs.load(Ordering::SeqCst), 2);
}

#[test]
fn a_run_that_just_succeeded_is_known_for_a_while() {
    let lab = lab();
    let gate = Gate::new();
    let tt1 = ap1(PageId::Timetable);
    let tt2 = ap2(PageId::Timetable);
    let marks = ap1(PageId::Marks);
    let run = lab.hold(tt1.clone(), &gate, RunOpts::default());
    assert!(lab.flight.is_running(&tt1));
    assert!(!lab.flight.succeeded_within(&tt1, 60_000));
    gate.open();
    block_on(run.result).unwrap();
    assert!(!lab.flight.is_running(&tt1));
    // The screen comes back: the fetch that finished meanwhile counts, for a while.
    lab.clock.advance(59_000);
    assert!(lab.flight.succeeded_within(&tt1, 60_000));
    assert!(!lab.flight.succeeded_within(&tt2, 60_000));
    lab.clock.advance(2_000);
    assert!(!lab.flight.succeeded_within(&tt1, 60_000));
    // A failure doesn't count.
    let failed = lab
        .flight
        .start::<()>(marks.clone(), "f2", RunOpts::default(), async {
            Err(CoreError::Offline)
        });
    assert_eq!(
        block_on(failed.result),
        Err(FlightError::Failed(CoreError::Offline))
    );
    assert!(!lab.flight.succeeded_within(&marks, 60_000));
}

#[test]
fn at_most_the_lane_count_runs_at_once() {
    let lab = lab();
    let keys = [
        ap1(PageId::Attendance),
        ap1(PageId::Marks),
        ap1(PageId::Exams),
    ];
    let gates: Vec<Gate> = (0..3).map(|_| Gate::new()).collect();
    let runs: Vec<Run<String>> = keys
        .iter()
        .zip(&gates)
        .map(|(key, gate)| lab.hold(key.clone(), gate, AUTO))
        .collect();
    assert_eq!(
        [
            started(&lab, &keys[0]),
            started(&lab, &keys[1]),
            started(&lab, &keys[2])
        ],
        [true, true, false]
    );
    // Waiting counts as running: a page shown again joins it.
    assert!(lab.flight.is_running(&keys[2]));
    assert!(lab.hold(keys[2].clone(), &gates[2], AUTO).joined);
    assert_eq!(lab.flight.running_pages(), ["attendance", "marks"]);
    gates[0].open();
    block_on(runs[0].result.clone()).unwrap();
    assert!(started(&lab, &keys[2]));
    assert!(lab.logged("queued exams") && lab.logged("started exams"));
    for gate in &gates {
        gate.open();
    }
    for run in runs {
        block_on(run.result).unwrap();
    }
}

#[test]
fn a_stale_automatic_run_off_screen_is_dropped_but_not_a_user_or_uncached_one() {
    let lab = lab();
    lab.lanes.store(1, Ordering::SeqCst);
    let gate = Gate::new();
    let blocker = lab.hold(ap1(PageId::Profile), &gate, AUTO);
    let done = Gate::opened();
    let marks = ap1(PageId::Marks);
    let auto = lab.hold(marks.clone(), &done, AUTO);
    let user = lab.hold(ap1(PageId::Exams), &done, RunOpts { user: true, ..AUTO });
    let uncached = lab.hold(
        ap1(PageId::Grades),
        &done,
        RunOpts {
            has_cache: false,
            ..AUTO
        },
    );
    // Joined by the student: never dropped either.
    let asked = lab.hold(ap1(PageId::Timetable), &done, AUTO);
    let promoted = lab.hold(
        ap1(PageId::Timetable),
        &done,
        RunOpts { user: true, ..AUTO },
    );
    assert!(promoted.joined);
    lab.clock.advance(60_000 + 1);
    gate.open();
    block_on(blocker.result).unwrap();
    assert_eq!(block_on(auto.result), Err(FlightError::Dropped));
    assert!(!block_on(auto.started));
    assert_eq!(block_on(user.result), Ok("exams".into()));
    assert_eq!(block_on(uncached.result), Ok("grades".into()));
    assert_eq!(block_on(asked.result), Ok("timetable".into()));
    assert_eq!(block_on(promoted.result), Ok("timetable".into()));
    // Dropped is not "just fetched", and the next open fetches again.
    assert!(!lab.flight.succeeded_within(&marks, 60_000));
    assert!(!lab.flight.is_running(&marks));
    assert!(!lab.hold(marks, &done, AUTO).joined);
    assert!(lab.logged("dropped marks"));
}

#[test]
fn fewer_lanes_never_stop_running_runs() {
    let lab = lab();
    lab.lanes.store(4, Ordering::SeqCst);
    let keys = [
        ap1(PageId::Attendance),
        ap1(PageId::Marks),
        ap1(PageId::Exams),
        ap1(PageId::Timetable),
        ap1(PageId::Profile),
    ];
    let gates: Vec<Gate> = keys.iter().map(|_| Gate::new()).collect();
    let runs: Vec<Run<String>> = keys
        .iter()
        .zip(&gates)
        .map(|(key, gate)| lab.hold(key.clone(), gate, AUTO))
        .collect();
    assert_eq!(lab.flight.running_pages().len(), 4);
    // Slow: four lanes become two, but the four running go on; the fifth waits.
    lab.flight.fetched("f0", 4_001, false);
    assert_eq!(lab.flight.running_pages().len(), 4);
    assert!(!started(&lab, &keys[4]));
    for gate in &gates[..2] {
        gate.open();
    }
    for run in &runs[..2] {
        block_on(run.result.clone()).unwrap();
    }
    assert!(!started(&lab, &keys[4]), "two still run: no lane free");
    gates[2].open();
    block_on(runs[2].result.clone()).unwrap();
    assert!(started(&lab, &keys[4]), "one running: the fifth starts");
    assert_eq!(lab.lines_starting("lanes"), 1);
    for gate in &gates {
        gate.open();
    }
    for run in runs {
        block_on(run.result).unwrap();
    }
}

#[test]
fn cancel_all_cancels_waiting_and_running_and_forgets_success() {
    let lab = lab();
    lab.lanes.store(1, Ordering::SeqCst);
    let tt = ap1(PageId::Timetable);
    let profile = ap1(PageId::Profile);
    let marks = ap1(PageId::Marks);
    block_on(lab.hold(tt.clone(), &Gate::opened(), AUTO).result).unwrap();
    assert!(lab.flight.succeeded_within(&tt, 60_000));
    let gate = Gate::new();
    let running = lab.hold(profile.clone(), &gate, AUTO);
    let waiting = lab.hold(marks.clone(), &gate, AUTO);
    assert!(started(&lab, &profile) && !started(&lab, &marks));
    lab.flight.cancel_all();
    assert_eq!(block_on(running.result), Err(FlightError::Cancelled));
    assert_eq!(block_on(waiting.result), Err(FlightError::Cancelled));
    // A cancelled waiting run never gets a lane.
    assert!(!block_on(waiting.started));
    assert!(!lab.flight.succeeded_within(&tt, 60_000));
    assert!(!lab.flight.is_running(&profile));
    assert!(lab.flight.running_pages().is_empty());
    // The next start runs afresh instead of joining a cancelled run.
    assert!(!lab.hold(marks, &Gate::opened(), AUTO).joined);
}

#[test]
fn waiting_runs_go_by_their_live_priority() {
    let lab = lab();
    lab.lanes.store(1, Ordering::SeqCst);
    let gate = Gate::new();
    let blocker = lab.hold(ap1(PageId::Profile), &gate, AUTO);
    let order = Arc::new(Mutex::new(Vec::<String>::new()));
    let queue = |key: RunKey, opts: RunOpts| {
        let (order, name) = (order.clone(), key.to_string());
        lab.flight
            .start(key, &format!("f.{name}"), opts, async move {
                order.lock().unwrap().push(name);
                Ok(())
            })
    };
    let bg = RunOpts {
        source: RunSource::Background,
        user: false,
        has_cache: false,
        priority: None,
    };
    let mut runs = vec![
        queue(ap1(PageId::Grades), bg),
        queue(ap1(PageId::Marks), bg),
        queue(ap2(PageId::Timetable), bg),
        queue(ap1(PageId::Timetable), AUTO),
        queue(ap1(PageId::Attendance), AUTO),
        queue(ap1(PageId::Exams), RunOpts { user: true, ..AUTO }),
    ];
    // Joining lifts a background run to the joiner's source, or to its explicit priority.
    runs.push(queue(ap1(PageId::Marks), AUTO));
    runs.push(queue(
        ap2(PageId::Timetable),
        RunOpts {
            priority: Some(200),
            ..AUTO
        },
    ));
    // A caller that leaves takes its waiter with it.
    let extra = queue(ap1(PageId::Grades), bg);
    assert_eq!(lab.flight.waiters(&ap1(PageId::Grades)), Some(2));
    drop(extra);
    assert_eq!(lab.flight.waiters(&ap1(PageId::Grades)), Some(1));
    // Shown after it queued: moves up at once.
    lab.flight.shown("attendance", true);

    gate.open();
    block_on(blocker.result).unwrap();
    for run in runs {
        block_on(run.result).unwrap();
    }
    assert_eq!(
        *order.lock().unwrap(),
        [
            "exams//AP1",
            "attendance//AP1",
            "timetable//AP2",
            "marks//AP1",
            "timetable//AP1",
            "grades//AP1",
        ]
    );
}
