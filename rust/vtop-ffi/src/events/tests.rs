use super::*;
use vmate_domain::policy::problem::ProblemKind;

fn after(steps: &[bool]) -> Shown {
    steps.iter().fold(Shown::default(), |s, &on| s.next(on))
}

#[test]
fn app_shown_counts_resumes_only_after_leaving() {
    // The first start is not a comeback.
    assert_eq!(after(&[true]).resumes, 0);
    assert!(after(&[true]).on_screen());
    assert!(!after(&[true, false]).on_screen());
    assert_eq!(after(&[true, false, true]).resumes, 1);
    // A second start without a stop doesn't count.
    assert_eq!(after(&[true, false, true, true]).resumes, 1);
}

#[test]
fn an_old_activity_stopping_after_a_new_one_started_leaves_the_app_shown() {
    // A second MainActivity (from the launcher); the first one's onStop comes after.
    let both = after(&[true, true, false]);
    assert!(both.on_screen());
    assert!(!both.next(false).on_screen());
    // It never left, so the next start is no comeback... until both stopped.
    assert_eq!(after(&[true, true, false, true]).resumes, 0);
    assert_eq!(after(&[true, true, false, false, true]).resumes, 1);
}

struct Panics;

impl AppEvents for Panics {
    fn on_background_problem(&self, _problem: Problem) {
        panic!("listener threw");
    }

    fn on_activity(&self, _entries: Vec<ActivityEntry>) {
        panic!("listener threw");
    }

    fn on_consent(&self, _ask: ConsentAsk) {
        panic!("listener threw");
    }

    fn on_handover_status(&self, _flow: String, _request_id: String, _status: HandoverStatus) {
        panic!("listener threw");
    }

    fn is_flow_unattended(&self, _flow: String) -> bool {
        panic!("listener threw");
    }

    fn on_semesters(&self, _state: SemesterState) {
        panic!("listener threw");
    }

    fn on_sync_health(&self, _health: SyncHealth, _paused: Option<String>) {
        panic!("listener threw");
    }

    fn on_fetch_all(&self, _running: bool) {
        panic!("listener threw");
    }
    fn on_unseen_changes(&self, _count: u32) {}
    fn on_phase(&self, _phase: AppPhase) {}
}

struct Counts(Mutex<u32>);

impl AppEvents for Counts {
    fn on_background_problem(&self, _problem: Problem) {
        *self.0.lock().unwrap() += 1;
    }

    fn on_activity(&self, _entries: Vec<ActivityEntry>) {}

    fn on_consent(&self, _ask: ConsentAsk) {}

    fn on_handover_status(&self, _flow: String, _request_id: String, _status: HandoverStatus) {}

    fn is_flow_unattended(&self, _flow: String) -> bool {
        false
    }

    fn on_semesters(&self, _state: SemesterState) {}

    fn on_sync_health(&self, _health: SyncHealth, _paused: Option<String>) {}

    fn on_fetch_all(&self, _running: bool) {}
    fn on_unseen_changes(&self, _count: u32) {}
    fn on_phase(&self, _phase: AppPhase) {}
}

fn offline() -> Problem {
    Problem {
        kind: ProblemKind::Offline,
        title: "Offline".into(),
        message: "Connect and try again.".into(),
        flow: "f1".into(),
        retryable: true,
        user_initiated: false,
    }
}

#[test]
fn listener_panic_is_caught_and_logged() {
    let core = Core::for_test(std::env::temp_dir()).into_arc();
    core.set_events(Arc::new(Panics));
    let pushing = core.clone();
    let task = core.schedule.runtime.spawn("f1", async move {
        pushing
            .events
            .tell("background_problem", |e| e.on_background_problem(offline()));
        "carried on"
    });
    assert_eq!(smol::future::block_on(task), "carried on");

    // The pool still runs work, and a later listener hears it.
    let counts = Arc::new(Counts(Mutex::new(0)));
    core.set_events(counts.clone());
    let pushing = core.clone();
    smol::future::block_on(core.schedule.runtime.spawn("f2", async move {
        pushing
            .events
            .tell("background_problem", |e| e.on_background_problem(offline()));
    }));
    assert_eq!(*counts.0.lock().unwrap(), 1);
}

#[test]
fn resumes_follow_app_shown() {
    let core = Core::for_test(std::env::temp_dir());
    core.app_shown("f".into(), true);
    core.app_shown("f".into(), false);
    core.app_shown("f".into(), true);
    assert_eq!(core.resumes(), 1);
}
