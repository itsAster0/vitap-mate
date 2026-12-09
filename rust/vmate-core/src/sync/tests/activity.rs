use std::sync::{Arc, Mutex};

use futures_lite::future::{block_on, poll_once};

use crate::runtime::{Clock, ManualClock};
use crate::sync::activity::{Activity, ActivityState, KEEP};
use vmate_domain::activity::{ActivityEntry, ActivityRun};
use vmate_domain::policy::problem::CoreError;
use vmate_domain::policy::problem::{Problem, ProblemKind};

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
fn a_finished_run_tops_recent_and_offline_is_the_latest_runs_problem() {
    let offline = Problem {
        kind: ProblemKind::Offline,
        title: "Offline".into(),
        message: "Connect and try again.".into(),
        flow: "f1".into(),
        retryable: true,
        user_initiated: true,
        scope: None,
    };
    let started = ActivityState::default().started(entry(1)).started(entry(2));
    assert_eq!(started.running, [entry(1), entry(2)]);
    let state = started.finished(
        1,
        done(
            1,
            ActivityRun::Failed {
                ms: 0,
                problem: offline,
            },
        ),
    );
    assert_eq!(state.running, [entry(2)]);
    assert!(matches!(
        state.recent.first(),
        Some(ActivityEntry {
            run: ActivityRun::Failed { problem, .. },
            ..
        }) if problem.kind == ProblemKind::Offline
    ));
    let done_state = state.finished(2, done(2, ActivityRun::Done { ms: 0 }));
    assert!(matches!(
        done_state.recent.first(),
        Some(ActivityEntry {
            run: ActivityRun::Done { .. },
            ..
        })
    ));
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
    assert!(matches!(
        activity.state().recent.first(),
        Some(ActivityEntry {
            run: ActivityRun::Failed { problem, .. },
            ..
        }) if problem.kind == ProblemKind::Offline
    ));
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
