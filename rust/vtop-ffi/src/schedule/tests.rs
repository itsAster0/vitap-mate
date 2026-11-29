//! Ports of Kotlin's `FetchQueueTest`, `SingleFlightTest` and `ActivityTest`. Times come from
//! the test's clock; nothing sleeps.

use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use smol::future::{block_on, poll_once};

use super::RunKey;
use super::activity::{Activity, ActivityEntry, ActivityRun, ActivityState, KEEP};
use super::flight::{Flight, FlightError, Run, RunOpts};
use super::queue::{
    FetchQueue, MAX_AGE_BONUS, QueueConfig, QueueEffect, QueueEvent, RunSource, Slot, Ticket,
    priority,
};
use crate::CoreError;
use crate::page_watch::PageId;
use crate::problem::{Problem, ProblemKind};
use crate::runtime::{Clock, ManualClock, Runtime};

fn page_key(page: PageId, semester: Option<&str>) -> RunKey {
    RunKey::Page {
        page,
        item: String::new(),
        semester: semester.map(str::to_owned),
    }
}

fn ap1(page: PageId) -> RunKey {
    page_key(page, Some("AP1"))
}

fn ap2(page: PageId) -> RunKey {
    page_key(page, Some("AP2"))
}

#[test]
fn run_key_display_matches_old_strings() {
    assert_eq!(ap1(PageId::Attendance).to_string(), "attendance//AP1");
    assert_eq!(page_key(PageId::Marks, None).to_string(), "marks//null");
    assert_eq!(
        RunKey::Page {
            page: PageId::AttendanceDetail,
            item: "CSE1001.TH".into(),
            semester: Some("AP1".into()),
        }
        .to_string(),
        "attendance_detail/CSE1001.TH/AP1"
    );
    assert_eq!(
        RunKey::Page {
            page: PageId::GeneralOuting,
            item: "general".into(),
            semester: None,
        }
        .to_string(),
        "outing/general/null"
    );
    assert_eq!(
        RunKey::Semesters {
            semester: Some("AP1".into())
        }
        .to_string(),
        "semesters//AP1"
    );
    assert_eq!(
        RunKey::Semesters { semester: None }.to_string(),
        "semesters//null"
    );
    assert_eq!(
        RunKey::Calendar {
            semester: "AP1".into()
        }
        .to_string(),
        "calendar/AP1"
    );
    assert_eq!(
        RunKey::Exams {
            semester: "AP1".into()
        }
        .to_string(),
        "exams/AP1"
    );
    assert_eq!(RunKey::Sweep.to_string(), "sweep");
    assert_eq!(RunKey::Proof.to_string(), "proof");
    assert_eq!(RunKey::FetchAll.to_string(), "fetch_all");

    assert!(ap1(PageId::Attendance).uses_lane());
    assert!(RunKey::Semesters { semester: None }.uses_lane());
    assert!(
        RunKey::Calendar {
            semester: "AP1".into()
        }
        .uses_lane()
    );
    assert!(!RunKey::Proof.uses_lane());
    assert!(!RunKey::FetchAll.uses_lane());
}

// FetchQueue: its decisions, event by event.

const CONFIG: QueueConfig = QueueConfig {
    fetch_lanes: 1,
    lanes_max: 1,
    queue_drop_ms: 10_000,
    slow_fetch_ms: 5_000,
    ..QueueConfig::DEFAULT
};

#[derive(Default)]
struct Q(FetchQueue);

impl Q {
    fn on_with(&mut self, event: QueueEvent, now: i64, config: QueueConfig) -> Vec<QueueEffect> {
        let step = std::mem::take(&mut self.0).next(event, now, config);
        self.0 = step.queue;
        step.effects
    }

    fn on(&mut self, event: QueueEvent, now: i64) -> Vec<QueueEffect> {
        self.on_with(event, now, CONFIG)
    }

    fn start_with(
        &mut self,
        key: RunKey,
        at: i64,
        source: RunSource,
        user: bool,
        has_cache: bool,
        priority_override: Option<i64>,
    ) -> (u64, Vec<QueueEffect>) {
        let flow = format!("f.{key}");
        let ticket = Ticket {
            id: self.0.next_id,
            key,
            flow,
            source,
            priority: priority_override,
            user,
            has_cache,
            waiters: 1,
            at,
            logged: false,
        };
        let id = ticket.id;
        (id, self.on(QueueEvent::Start(ticket), at))
    }

    fn start_at(
        &mut self,
        key: RunKey,
        at: i64,
        user: bool,
        has_cache: bool,
    ) -> (u64, Vec<QueueEffect>) {
        self.start_with(key, at, RunSource::Screen, user, has_cache, None)
    }

    fn start(&mut self, key: RunKey) -> (u64, Vec<QueueEffect>) {
        self.start_at(key, 0, false, true)
    }
}

fn finished(id: u64, key: RunKey, succeeded: bool) -> QueueEvent {
    QueueEvent::Finished {
        ticket_id: id,
        key,
        flow: "f".into(),
        succeeded,
        offline: false,
    }
}

fn shown(page: &str, on: bool) -> QueueEvent {
    QueueEvent::Shown {
        page: page.into(),
        on,
    }
}

fn fetched(ms: i64, udp: bool) -> QueueEvent {
    QueueEvent::Fetched {
        flow: "f".into(),
        ms,
        udp,
    }
}

/// `"<msg> <page>"` per log effect (`null` without a page, as Kotlin printed it).
fn logs(effects: &[QueueEffect]) -> Vec<String> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            QueueEffect::Log { msg, fields, .. } => {
                let page = fields
                    .iter()
                    .find(|(key, _)| *key == "page")
                    .map_or("null", |(_, value)| value.as_str());
                Some(format!("{msg} {page}"))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_free_lane_starts_the_run_at_once_and_the_next_waits_with_a_queued_line() {
    let mut q = Q::default();
    let (a, first) = q.start(ap1(PageId::Attendance));
    assert_eq!(first, vec![QueueEffect::Go(a)]);
    let (b, second) = q.start(ap1(PageId::Marks));
    assert!(!second.iter().any(|e| matches!(e, QueueEffect::Go(_))));
    assert_eq!(logs(&second), ["queued marks"]);
    assert_eq!(q.0.running_pages(), ["attendance"]);
    assert_eq!(q.0.active(&ap1(PageId::Marks)).map(|t| t.id), Some(b));
    // The lane frees: marks starts, and says it waited.
    let done = q.on(finished(a, ap1(PageId::Attendance), true), 300);
    assert!(done.contains(&QueueEffect::Go(b)));
    assert_eq!(logs(&done), ["started marks"]);
    assert_eq!(q.0.running_pages(), ["marks"]);
}

#[test]
fn success_is_remembered_across_the_next_run_and_a_failure_keeps_the_old_one() {
    let mut q = Q::default();
    let tt = ap1(PageId::Timetable);
    let marks = ap1(PageId::Marks);
    let (a, _) = q.start(tt.clone());
    q.on(finished(a, tt.clone(), true), 1_000);
    assert!(matches!(q.0.slots.get(&tt), Some(Slot::Cooldown { .. })));
    assert!(q.0.succeeded_within(&tt, 60_000, 2_000));
    // Fetched again and failed: the success before it still counts.
    let (b, _) = q.start_at(tt.clone(), 2_000, false, true);
    assert!(q.0.succeeded_within(&tt, 60_000, 2_000));
    q.on(finished(b, tt.clone(), false), 3_000);
    assert_eq!(
        q.0.slots.get(&tt),
        Some(&Slot::Cooldown {
            succeeded_at: 1_000
        })
    );
    // A failure with no success before leaves nothing.
    let (c, _) = q.start(marks.clone());
    q.on(finished(c, marks.clone(), false), 0);
    assert_eq!(q.0.slots.get(&marks), None);
    assert!(!q.0.succeeded_within(&marks, 60_000, 0));
}

#[test]
fn a_late_end_of_an_older_run_leaves_the_new_one_alone() {
    let mut q = Q::default();
    let marks = ap1(PageId::Marks);
    let (a, _) = q.start(marks.clone());
    q.on(QueueEvent::CancelAll, 0);
    let (b, _) = q.start(marks.clone());
    q.on(finished(a, marks.clone(), false), 0);
    assert_eq!(q.0.active(&marks).map(|t| t.id), Some(b));
}

#[test]
fn leaving_a_page_drops_its_stale_automatic_run_at_once() {
    let mut q = Q::default();
    q.start(ap1(PageId::Profile));
    q.on(shown("marks", true), 0);
    let (marks, _) = q.start(ap1(PageId::Marks));
    // Shown: never dropped, however long it waits.
    assert!(
        !q.on(fetched(100, false), 20_000)
            .iter()
            .any(|e| matches!(e, QueueEffect::Drop(_)))
    );
    // The student leaves marks long after it queued: dropped now, not when a lane frees.
    let left = q.on(shown("marks", false), 20_000);
    assert!(left.contains(&QueueEffect::Drop(marks)));
    assert_eq!(logs(&left), ["dropped marks"]);
    assert!(q.0.active(&ap1(PageId::Marks)).is_none());
}

#[test]
fn asking_for_a_waiting_run_moves_it_ahead_and_keeps_it_from_being_dropped() {
    let mut q = Q::default();
    let (blocker, _) = q.start(ap1(PageId::Profile));
    let (exams, _) = q.start(ap1(PageId::Exams));
    let (marks, _) = q.start(ap1(PageId::Marks));
    q.on(
        QueueEvent::Join {
            key: ap1(PageId::Marks),
            source: RunSource::Screen,
            priority: None,
            user: true,
        },
        0,
    );
    let active = q.0.active(&ap1(PageId::Marks)).unwrap();
    assert!(active.user);
    assert_eq!(active.waiters, 2);
    // Past the drop time: exams goes, marks (asked) stays and gets the lane first.
    let freed = q.on(finished(blocker, ap1(PageId::Profile), true), 20_000);
    assert!(freed.contains(&QueueEffect::Drop(exams)));
    assert!(freed.contains(&QueueEffect::Go(marks)));
}

#[test]
fn priority_formula_parts_and_caps() {
    let mut q = Q::default();
    q.start(ap1(PageId::Profile)); // holds the 1 lane
    let (_, queued) = q.start_with(
        ap1(PageId::Marks),
        1_000,
        RunSource::Sweep,
        false,
        false,
        None,
    );
    let ticket = q.0.active(&ap1(PageId::Marks)).unwrap().clone();
    // Sweep (40) + 1 waiter (20) = 60 at t = 1_000.
    assert_eq!(priority(&ticket, &q.0, 1_000, CONFIG), 60);
    // Log line for `queued` includes numeric priority, waiters and source.
    let fields = queued
        .iter()
        .find_map(|e| match e {
            QueueEffect::Log {
                msg: "queued",
                fields,
                ..
            } => Some(fields),
            _ => None,
        })
        .expect("queued log line");
    assert!(fields.contains(&("priority", "60".into())), "{fields:?}");
    assert!(fields.contains(&("waiters", "1".into())), "{fields:?}");
    assert!(fields.contains(&("source", "sweep".into())), "{fields:?}");

    // Shown adds shown_weight (300).
    q.on(shown("marks", true), 1_000);
    assert_eq!(priority(&ticket, &q.0, 1_000, CONFIG), 360);

    // Age adds 1 pt/s up to MAX_AGE_BONUS.
    assert_eq!(priority(&ticket, &q.0, 11_000, CONFIG), 370);
    assert_eq!(
        priority(&ticket, &q.0, 1_000 + 10_000_000, CONFIG),
        360 + MAX_AGE_BONUS
    );

    // User ask beats any automatic run, even an on-screen, max-aged screen run with many waiters.
    let mut auto_max = ticket.clone();
    auto_max.source = RunSource::Screen;
    auto_max.waiters = 10;
    let user_min = Ticket {
        id: 99,
        key: ap1(PageId::Exams),
        flow: "f.user".into(),
        source: RunSource::Background,
        priority: None,
        user: true,
        has_cache: false,
        waiters: 0,
        at: 1_000 + 10_000_000,
        logged: false,
    };
    assert!(
        priority(&user_min, &q.0, 1_000 + 10_000_000, CONFIG)
            > priority(&auto_max, &q.0, 1_000 + 10_000_000, CONFIG)
    );

    // Explicit priority override replaces source base while keeping live bonuses.
    let mut custom = ticket.clone();
    custom.priority = Some(500);
    assert_eq!(priority(&custom, &q.0, 1_000, CONFIG), 500 + 300 + 20);
}

#[test]
fn queue_orders_by_source_waiters_leave_shown_age_and_deterministic_ties() {
    // 1) Source hierarchy at equal waiters/age: Screen > Sync > Sweep > History > Background.
    let mut q = Q::default();
    let (blocker, _) = q.start(ap1(PageId::Profile));
    let (bg, _) = q.start_with(
        ap1(PageId::Grades),
        0,
        RunSource::Background,
        false,
        false,
        None,
    );
    let (hist, _) = q.start_with(
        ap1(PageId::AttendanceDetail),
        0,
        RunSource::History,
        false,
        false,
        None,
    );
    let (sweep, _) = q.start_with(ap1(PageId::Exams), 0, RunSource::Sweep, false, false, None);
    let (sync, _) = q.start_with(
        ap1(PageId::Timetable),
        0,
        RunSource::Sync,
        false,
        false,
        None,
    );
    let (screen, _) = q.start_with(ap1(PageId::Marks), 0, RunSource::Screen, false, false, None);
    let ids: Vec<u64> = q.0.waiting(0, CONFIG).into_iter().map(|t| t.id).collect();
    assert_eq!(ids, vec![screen, sync, sweep, hist, bg]);

    // 2) Waiters: joining raises priority; leaving lowers it back; stale ticket_id Leave is ignored.
    q.on(
        QueueEvent::Join {
            key: ap1(PageId::Exams),
            source: RunSource::Sweep,
            priority: None,
            user: false,
        },
        0,
    );
    q.on(
        QueueEvent::Join {
            key: ap1(PageId::Exams),
            source: RunSource::Sweep,
            priority: None,
            user: false,
        },
        0,
    );
    // Exams (Sweep 40 + 3*20 = 100) now beats Sync (60 + 20 = 80).
    let ids: Vec<u64> = q.0.waiting(0, CONFIG).into_iter().map(|t| t.id).collect();
    assert_eq!(ids[..2], [screen, sweep]);
    // Leaving twice lowers Exams back below Sync.
    q.on(
        QueueEvent::Leave {
            ticket_id: sweep,
            key: ap1(PageId::Exams),
        },
        0,
    );
    q.on(
        QueueEvent::Leave {
            ticket_id: sweep,
            key: ap1(PageId::Exams),
        },
        0,
    );
    // Wrong ticket_id is ignored.
    q.on(
        QueueEvent::Leave {
            ticket_id: sweep + 999,
            key: ap1(PageId::Exams),
        },
        0,
    );
    assert_eq!(q.0.active(&ap1(PageId::Exams)).unwrap().waiters, 1);
    let ids: Vec<u64> = q.0.waiting(0, CONFIG).into_iter().map(|t| t.id).collect();
    assert_eq!(ids, vec![screen, sync, sweep, hist, bg]);

    // 3) Age bonus: after 150s, Grades (Background, at=0 -> 20 + 150 = 170) beats a fresh Screen (120).
    let (fresh_screen, _) = q.start_with(
        ap1(PageId::Attendance),
        150_000,
        RunSource::Screen,
        false,
        false,
        None,
    );
    let waiting = q.0.waiting(150_000, CONFIG);
    let bg_pos = waiting.iter().position(|t| t.id == bg).unwrap();
    let fresh_pos = waiting.iter().position(|t| t.id == fresh_screen).unwrap();
    assert!(bg_pos < fresh_pos, "{waiting:?}");

    // 4) Started log carries numeric priority, waiters and source.
    let started = q.on(finished(blocker, ap1(PageId::Profile), true), 150_000);
    let fields = started
        .iter()
        .find_map(|e| match e {
            QueueEffect::Log {
                msg: "started",
                fields,
                ..
            } => Some(fields),
            _ => None,
        })
        .expect("started log line");
    assert!(fields.iter().any(|(k, _)| *k == "priority"), "{fields:?}");
    assert!(fields.iter().any(|(k, _)| *k == "waiters"), "{fields:?}");
    assert!(fields.iter().any(|(k, _)| *k == "source"), "{fields:?}");

    // 5) Deterministic ties: equal priority breaks by oldest (`at`), then lowest `id`.
    let mut tq = Q::default();
    tq.start(ap1(PageId::Profile));
    let (newer_low_id, _) = tq.start_with(
        ap1(PageId::Marks),
        500,
        RunSource::Screen,
        false,
        false,
        None,
    );
    let (older_high_id, _) = tq.start_with(
        ap1(PageId::Exams),
        100,
        RunSource::Screen,
        false,
        false,
        None,
    );
    let (same_at_a, _) = tq.start_with(
        ap1(PageId::Timetable),
        500,
        RunSource::Screen,
        false,
        false,
        None,
    );
    let (same_at_b, _) = tq.start_with(
        ap1(PageId::Grades),
        500,
        RunSource::Screen,
        false,
        false,
        None,
    );
    // At now = 500, waited_s = 0 for all four (100ms..500ms < 1000ms), so all tie on priority 120.
    let order: Vec<u64> =
        tq.0.waiting(500, CONFIG)
            .into_iter()
            .map(|t| t.id)
            .collect();
    assert_eq!(
        order,
        vec![older_high_id, newer_low_id, same_at_a, same_at_b]
    );
}

/// The lanes after a run of `key` ended, `offline` or not.
fn ended(q: &mut Q, key: RunKey, offline: bool, config: QueueConfig) -> i32 {
    let id = q.0.next_id;
    let ticket = Ticket {
        id,
        key: key.clone(),
        flow: "f".into(),
        source: RunSource::Screen,
        priority: None,
        user: true,
        has_cache: false,
        waiters: 1,
        at: 0,
        logged: false,
    };
    q.on_with(QueueEvent::Start(ticket), 0, config);
    let event = QueueEvent::Finished {
        ticket_id: id,
        key,
        flow: "f".into(),
        succeeded: !offline,
        offline,
    };
    q.on_with(event, 0, config);
    q.0.lanes
}

#[test]
fn network_failures_halve_the_lanes_and_quick_fetches_add_one_back() {
    let aimd = QueueConfig {
        fetch_lanes: 10,
        lanes_min: 2,
        lanes_max: 40,
        ..CONFIG
    };
    let marks = ap1(PageId::Marks);
    let mut q = Q::default();
    q.on_with(shown("marks", true), 0, aimd);
    assert_eq!(q.0.lanes, 10, "starts at fetch_lanes");
    // Offline or VTOP down: half each time, never under the minimum.
    assert_eq!(ended(&mut q, marks.clone(), true, aimd), 5);
    let halved = q.on_with(shown("marks", true), 0, aimd);
    assert!(logs(&halved).is_empty(), "logged once, when it changed");
    assert_eq!(ended(&mut q, marks.clone(), true, aimd), 2);
    assert_eq!(ended(&mut q, marks.clone(), true, aimd), 2);
    // Other failures (OTP, parse, credentials) and plain successes leave it.
    assert_eq!(ended(&mut q, marks.clone(), false, aimd), 2);
    // A run of a key with no lane (Fetch all) says nothing about the link.
    assert_eq!(ended(&mut q, RunKey::FetchAll, true, aimd), 2);
    // Each quick fetch adds one, up to the maximum.
    let more = q.on_with(fetched(100, false), 0, aimd);
    assert_eq!(q.0.lanes, 3);
    assert_eq!(logs(&more), ["lanes null"]);
    for _ in 0..50 {
        q.on_with(fetched(100, false), 0, aimd);
    }
    assert_eq!(q.0.lanes, 40);
    // A slow one halves it too.
    q.on_with(fetched(9_000, false), 0, aimd);
    assert_eq!(q.0.lanes, 20);
    // Over UDP: one lane however fast, and back to the limit after.
    for _ in 0..3 {
        q.on_with(fetched(100, true), 0, aimd);
    }
    assert_eq!(q.0.lanes, 1);
    assert!(q.0.slow(aimd));
    q.on_with(fetched(100, false), 0, aimd);
    assert_eq!(q.0.lanes, 21);
    // Sign-out: the next account starts from fetch_lanes.
    q.on_with(QueueEvent::CancelAll, 0, aimd);
    q.on_with(shown("marks", true), 0, aimd);
    assert_eq!(q.0.lanes, 10);
    // A new fetch_lanes (Developer) starts over from it.
    let start = QueueConfig {
        fetch_lanes: 6,
        ..aimd
    };
    q.on_with(shown("marks", true), 0, start);
    assert_eq!(q.0.lanes, 6);
}

#[test]
fn sign_out_cancels_every_run_and_forgets_successes() {
    let mut q = Q::default();
    let (a, _) = q.start(ap1(PageId::Profile));
    q.on(finished(a, ap1(PageId::Profile), true), 0);
    let (b, _) = q.start(ap1(PageId::Marks));
    let (c, _) = q.start(ap1(PageId::Exams));
    assert_eq!(
        q.on(QueueEvent::CancelAll, 0),
        vec![QueueEffect::Cancel(b), QueueEffect::Cancel(c)]
    );
    assert!(q.0.slots.is_empty());
    assert!(q.0.running_pages().is_empty());
    // Ids keep counting, so a late end of a cancelled run can't match a new one.
    assert_eq!(q.0.next_id, c + 1);
}

// Flight: runs on the executor; the clock is the test's and log lines are collected.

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
    // Sign-out forgets.
    block_on(
        lab.flight
            .start(tt1.clone(), "f3", RunOpts::default(), async { Ok(()) })
            .result,
    )
    .unwrap();
    lab.flight.cancel_all();
    assert!(!lab.flight.succeeded_within(&tt1, 60_000));
}

#[test]
fn sign_out_cancels_every_run() {
    let lab = lab();
    let gate = Gate::new();
    let marks = ap1(PageId::Marks);
    let run = lab.hold(marks.clone(), &gate, RunOpts::default());
    lab.flight.cancel_all();
    assert_eq!(block_on(run.result), Err(FlightError::Cancelled));
    let again = lab
        .flight
        .start(marks, "f2", RunOpts::default(), async { Ok(()) });
    assert!(!again.joined);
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
fn user_ask_beats_on_screen_beats_left_beats_background() {
    let lab = lab();
    lab.lanes.store(1, Ordering::SeqCst);
    lab.flight.shown("attendance", true);
    let gate = Gate::new();
    let blocker = lab.hold(ap1(PageId::Profile), &gate, AUTO);
    let order = Arc::new(Mutex::new(Vec::<String>::new()));
    let queue = |key: RunKey, user: bool, source: RunSource| {
        let order = order.clone();
        let name = key.to_string();
        let flow = format!("f.{name}");
        let opts = RunOpts {
            source,
            user,
            has_cache: true,
            priority: None,
        };
        lab.flight.start(key, &flow, opts, async move {
            order.lock().unwrap().push(name);
            Ok(())
        })
    };
    let runs = [
        queue(ap1(PageId::Marks), false, RunSource::Background),
        queue(ap1(PageId::Timetable), false, RunSource::Screen),
        queue(ap1(PageId::Exams), true, RunSource::Screen),
        queue(ap1(PageId::Attendance), false, RunSource::Screen),
    ];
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
            "timetable//AP1",
            "marks//AP1"
        ]
    );
}

#[test]
fn a_waiting_run_moves_with_its_page() {
    let lab = lab();
    lab.lanes.store(1, Ordering::SeqCst);
    let gate = Gate::new();
    let blocker = lab.hold(ap1(PageId::Profile), &gate, AUTO);
    let order = Arc::new(Mutex::new(Vec::<&str>::new()));
    let push = |name: &'static str| {
        let order = order.clone();
        async move {
            order.lock().unwrap().push(name);
            Ok(())
        }
    };
    let user_off = RunOpts {
        user: false,
        ..RunOpts::default()
    };
    lab.flight.shown("marks", true);
    let marks = lab
        .flight
        .start(ap1(PageId::Marks), "f1", user_off, push("marks"));
    let exams = lab
        .flight
        .start(ap1(PageId::Exams), "f2", user_off, push("exams"));
    // The student leaves marks for exams before a lane frees: nothing is cancelled, only moved.
    lab.flight.shown("marks", false);
    lab.flight.shown("exams", true);
    assert!(lab.flight.is_shown("exams") && !lab.flight.is_shown("marks"));
    assert!(lab.flight.is_running(&ap1(PageId::Marks)));
    gate.open();
    block_on(blocker.result).unwrap();
    block_on(marks.result).unwrap();
    block_on(exams.result).unwrap();
    assert_eq!(*order.lock().unwrap(), ["exams", "marks"]);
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
fn sign_out_cancels_waiting_runs_too() {
    let lab = lab();
    lab.lanes.store(1, Ordering::SeqCst);
    let gate = Gate::new();
    let marks = ap1(PageId::Marks);
    let running = lab.hold(ap1(PageId::Profile), &gate, AUTO);
    let waiting = lab.hold(marks.clone(), &gate, AUTO);
    lab.flight.cancel_all();
    assert_eq!(block_on(running.result), Err(FlightError::Cancelled));
    assert_eq!(block_on(waiting.result), Err(FlightError::Cancelled));
    assert!(!lab.flight.is_running(&marks));
    assert!(lab.flight.running_pages().is_empty());
    let again = lab.flight.start(marks, "f2", RunOpts::default(), async {
        Ok("fresh".to_owned())
    });
    assert!(!again.joined);
    assert_eq!(block_on(again.result), Ok("fresh".into()));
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
}

#[test]
fn joined_user_ask_promotes_and_never_drops() {
    let lab = lab();
    lab.lanes.store(1, Ordering::SeqCst);
    let gate = Gate::new();
    let blocker = lab.hold(ap1(PageId::Profile), &gate, AUTO);
    let done = Gate::opened();
    let exams = lab.hold(ap1(PageId::Exams), &done, AUTO);
    let marks = lab.hold(ap1(PageId::Marks), &done, AUTO);
    // The student opens marks: joining with `user` asks for it.
    let joined = lab.hold(ap1(PageId::Marks), &done, RunOpts::default());
    assert!(joined.joined);
    lab.clock.advance(60_000 + 1);
    gate.open();
    block_on(blocker.result).unwrap();
    assert_eq!(block_on(exams.result), Err(FlightError::Dropped));
    assert_eq!(block_on(marks.result), Ok("marks".into()));
    assert_eq!(block_on(joined.result), Ok("marks".into()));
}

#[test]
fn joining_a_background_run_promotes_it_out_of_background() {
    let lab = lab();
    lab.lanes.store(1, Ordering::SeqCst);
    let gate = Gate::new();
    let blocker = lab.hold(ap1(PageId::Profile), &gate, AUTO);
    let order = Arc::new(Mutex::new(Vec::<String>::new()));
    let queue = |key: RunKey, opts: RunOpts| {
        let order = order.clone();
        let name = key.to_string();
        let flow = format!("f.{name}");
        lab.flight.start(key, &flow, opts, async move {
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
    let exams = queue(ap1(PageId::Exams), bg);
    let marks = queue(ap1(PageId::Marks), bg);
    let timetable = queue(ap1(PageId::Timetable), AUTO);
    // The user opens marks while its background fetch is queued: joining moves it ahead.
    lab.flight.shown("marks", true);
    let joined = queue(ap1(PageId::Marks), AUTO);
    assert!(joined.joined);
    gate.open();
    block_on(blocker.result).unwrap();
    for run in [exams, marks, timetable, joined] {
        block_on(run.result).unwrap();
    }
    assert_eq!(
        *order.lock().unwrap(),
        ["marks//AP1", "timetable//AP1", "exams//AP1"]
    );
}

#[test]
fn more_waiters_beat_fewer_and_leaving_lowers_priority_live() {
    let lab = lab();
    lab.lanes.store(1, Ordering::SeqCst);
    let gate = Gate::new();
    let blocker = lab.hold(ap1(PageId::Profile), &gate, AUTO);
    let order = Arc::new(Mutex::new(Vec::<&str>::new()));
    let queue = |key: RunKey, name: &'static str, opts: RunOpts| {
        let order = order.clone();
        lab.flight
            .start(key, &format!("f.{name}"), opts, async move {
                order.lock().unwrap().push(name);
                Ok(())
            })
    };
    let exams_key = ap1(PageId::Exams);
    let marks_key = ap1(PageId::Marks);
    let grades_key = ap1(PageId::Grades);

    // Three equal-source runs queued in order: exams, marks, grades.
    let exams = queue(exams_key.clone(), "exams", AUTO);
    let marks = queue(marks_key.clone(), "marks", AUTO);
    let grades = queue(grades_key.clone(), "grades", AUTO);
    assert_eq!(lab.flight.waiters(&marks_key), Some(1));
    assert_eq!(lab.flight.waiters(&grades_key), Some(1));

    // A second caller joins marks (2 waiters), and two join grades (3 waiters).
    let marks_j1 = queue(marks_key.clone(), "marks", AUTO);
    let grades_j1 = queue(grades_key.clone(), "grades", AUTO);
    let grades_j2 = queue(grades_key.clone(), "grades", AUTO);
    assert!(marks_j1.joined && grades_j1.joined && grades_j2.joined);
    assert_eq!(lab.flight.waiters(&marks_key), Some(2));
    assert_eq!(lab.flight.waiters(&grades_key), Some(3));

    // Both extra waiters on grades leave: grades drops from 3 waiters back to 1 (behind marks and older exams).
    drop(grades_j1);
    drop(grades_j2);
    assert_eq!(lab.flight.waiters(&grades_key), Some(1));

    // Starter of exams also leaves (0 waiters): exams still runs, just after marks (2) and grades (1).
    drop(exams);
    assert_eq!(lab.flight.waiters(&exams_key), Some(0));
    assert!(lab.flight.is_running(&exams_key));

    gate.open();
    block_on(blocker.result).unwrap();
    for run in [marks, marks_j1, grades] {
        block_on(run.result).unwrap();
    }
    // Wait for zero-waiter exams run to finish too by joining or polling a fresh start after.
    let exams_end = lab
        .flight
        .start(exams_key, "f.wait", AUTO, async { Ok(()) });
    block_on(exams_end.result).unwrap();
    assert_eq!(*order.lock().unwrap(), ["marks", "grades", "exams"]);
}

#[test]
fn age_bonus_prevents_background_starvation_on_flight() {
    let lab = lab();
    lab.lanes.store(1, Ordering::SeqCst);
    let gate = Gate::new();
    let blocker = lab.hold(ap1(PageId::Profile), &gate, AUTO);
    let order = Arc::new(Mutex::new(Vec::<&str>::new()));
    let queue = |key: RunKey, name: &'static str, opts: RunOpts| {
        let order = order.clone();
        lab.flight
            .start(key, &format!("f.{name}"), opts, async move {
                order.lock().unwrap().push(name);
                Ok(())
            })
    };
    let bg_uncached = RunOpts {
        source: RunSource::Background,
        user: false,
        has_cache: false,
        priority: None,
    };
    // Background run waits 150 s (age bonus +150 -> 170 total), then a fresh off-screen Screen run arrives (120).
    let bg = queue(ap1(PageId::Grades), "grades", bg_uncached);
    lab.clock.advance(150_000);
    let screen = queue(ap1(PageId::Marks), "marks", AUTO);

    gate.open();
    block_on(blocker.result).unwrap();
    block_on(bg.result).unwrap();
    block_on(screen.result).unwrap();
    assert_eq!(*order.lock().unwrap(), ["grades", "marks"]);
}

#[test]
fn explicit_priority_option_orders_and_promotes_on_join() {
    let lab = lab();
    lab.lanes.store(1, Ordering::SeqCst);
    let gate = Gate::new();
    let blocker = lab.hold(ap1(PageId::Profile), &gate, AUTO);
    let order = Arc::new(Mutex::new(Vec::<&str>::new()));
    let queue = |key: RunKey, name: &'static str, opts: RunOpts| {
        let order = order.clone();
        lab.flight
            .start(key, &format!("f.{name}"), opts, async move {
                order.lock().unwrap().push(name);
                Ok(())
            })
    };
    let normal = queue(ap1(PageId::Timetable), "timetable", AUTO);
    let boosted = queue(
        ap1(PageId::Marks),
        "marks",
        RunOpts {
            priority: Some(500),
            ..AUTO
        },
    );
    let low = queue(
        ap1(PageId::Exams),
        "exams",
        RunOpts {
            source: RunSource::Background,
            user: false,
            has_cache: false,
            priority: None,
        },
    );
    // Joining `exams` with an even higher explicit priority moves it to the front.
    let promoted = queue(
        ap1(PageId::Exams),
        "exams",
        RunOpts {
            priority: Some(800),
            ..AUTO
        },
    );
    assert!(promoted.joined);

    gate.open();
    block_on(blocker.result).unwrap();
    for run in [normal, boosted, low, promoted] {
        block_on(run.result).unwrap();
    }
    assert_eq!(*order.lock().unwrap(), ["exams", "marks", "timetable"]);
}

// Activity.

fn entry(n: u64) -> ActivityEntry {
    ActivityEntry {
        id: n,
        flow: format!("f{n}"),
        label: format!("Refreshing {n}"),
        started_at: n as i64,
        run: ActivityRun::Running,
    }
}

fn done(n: u64, run: ActivityRun) -> ActivityEntry {
    ActivityEntry { run, ..entry(n) }
}

#[test]
fn a_finished_run_leaves_running_and_tops_recent() {
    let started = ActivityState::default().started(entry(1)).started(entry(2));
    assert_eq!(started.running, [entry(1), entry(2)]);
    let finished = started.finished(1, done(1, ActivityRun::Done { ms: 5 }));
    assert_eq!(finished.running, [entry(2)]);
    assert_eq!(finished.recent, [done(1, ActivityRun::Done { ms: 5 })]);
}

#[test]
fn recent_keeps_the_newest_only() {
    let mut state = ActivityState::default();
    for n in 0..(KEEP as u64 + 5) {
        state = state.started(entry(n)).finished(n, entry(n));
    }
    assert_eq!(state.recent.len(), KEEP);
    assert_eq!(state.recent.first(), Some(&entry(KEEP as u64 + 4)));
    assert!(state.running.is_empty());
}

#[test]
fn offline_is_the_latest_runs_problem() {
    let offline = Problem {
        kind: ProblemKind::Offline,
        title: "Offline".into(),
        message: "Connect and try again.".into(),
        flow: "f1".into(),
        retryable: true,
        user_initiated: true,
    };
    let state = ActivityState::default().started(entry(1)).finished(
        1,
        done(
            1,
            ActivityRun::Failed {
                ms: 0,
                problem: offline,
            },
        ),
    );
    assert!(state.offline());
    assert!(
        !state
            .started(entry(2))
            .finished(2, done(2, ActivityRun::Done { ms: 0 }))
            .offline()
    );
}

#[test]
fn track_records_done_failed_and_cancelled_and_pushes_each_change() {
    let clock = ManualClock::default();
    let pushed = Arc::new(Mutex::new(Vec::<Vec<ActivityEntry>>::new()));
    let activity = Activity::new(Arc::new(clock.clone()), {
        let pushed = pushed.clone();
        Arc::new(move |entries| pushed.lock().unwrap().push(entries))
    });
    let ok = block_on(activity.track("Refreshing marks", "f1", async {
        clock.advance(40);
        Ok(3)
    }));
    assert_eq!(ok, Ok(3));
    let failed =
        block_on(activity.track::<()>("Refreshing exams", "f2", async { Err(CoreError::Offline) }));
    assert_eq!(failed, Err(CoreError::Offline));
    assert!(activity.state().offline());
    // Dropped while it runs: cancelled.
    let mut pending =
        Box::pin(activity.track::<()>("Refreshing grades", "f3", std::future::pending()));
    assert!(block_on(poll_once(&mut pending)).is_none());
    assert_eq!(activity.state().running.len(), 1);
    drop(pending);
    let state = activity.state();
    assert!(state.running.is_empty());
    let runs: Vec<_> = state
        .recent
        .iter()
        .map(|e| (e.label.as_str(), &e.run))
        .collect();
    assert!(matches!(
        runs.as_slice(),
        [
            ("Refreshing grades", ActivityRun::Cancelled { ms: 0 }),
            ("Refreshing exams", ActivityRun::Failed { .. }),
            ("Refreshing marks", ActivityRun::Done { ms: 40 }),
        ]
    ));
    // Started and finished, three times; the last push lists what the app shows.
    let pushed = pushed.lock().unwrap();
    assert_eq!(pushed.len(), 6);
    assert_eq!(pushed.last().map(Vec::len), Some(3));
    assert_eq!(clock.now_ms(), 40);
}
