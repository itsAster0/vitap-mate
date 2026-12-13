//! Unit tests for fetch queue priority, AIMD lanes, cooldowns, logs and [`RunKey`] identity.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use super::*;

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
        priority: Option<i64>,
    ) -> (u64, Vec<QueueEffect>) {
        let id = self.0.next_id;
        let ticket = Ticket {
            id,
            flow: format!("f.{key}"),
            key,
            source,
            priority,
            user,
            has_cache,
            waiters: 1,
            at,
            logged: false,
        };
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

fn finished(id: u64, key: RunKey, outcome: Outcome) -> QueueEvent {
    QueueEvent::Finished {
        ticket_id: id,
        key,
        flow: "f".into(),
        outcome,
    }
}

fn shown(page: &str, on: bool) -> QueueEvent {
    QueueEvent::Shown {
        page: page.into(),
        on,
    }
}

fn fetched(ms: i64) -> QueueEvent {
    QueueEvent::Fetched {
        flow: "f".into(),
        ms,
    }
}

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
fn run_key_display_lanes_and_course_page_identity() {
    let detail = RunKey::Page {
        page: PageId::AttendanceDetail,
        item: "CSE1001.TH".into(),
        semester: Some("AP1".into()),
    };
    for (key, shown, lane) in [
        (ap1(PageId::Attendance), "attendance//AP1", true),
        (page_key(PageId::Marks, None), "marks//null", true),
        (detail.clone(), "attendance_detail/CSE1001.TH/AP1", true),
        (
            RunKey::Semesters { semester: None },
            "semesters//null",
            true,
        ),
        (
            RunKey::Calendar {
                semester: "AP1".into(),
            },
            "calendar/AP1",
            true,
        ),
        (RunKey::Sweep, "sweep", false),
        (RunKey::Proof, "proof", false),
        (RunKey::FetchAll, "fetch_all", false),
        (RunKey::BackgroundSync, "background_sync", false),
    ] {
        assert_eq!((key.to_string().as_str(), key.uses_lane()), (shown, lane));
    }

    // CoursePageCourse ignores `item` for Eq/Ord/Hash/Display; other pages keep it distinct.
    let hash_of = |key: &RunKey| {
        let mut h = DefaultHasher::new();
        key.hash(&mut h);
        h.finish()
    };
    let page = PageId::CoursePageCourse {
        course_id: "CSE1001".into(),
        class_id: Some("AP202601".into()),
        insights: true,
    };
    let a = RunKey::Page {
        page: page.clone(),
        item: String::new(),
        semester: Some("AP1".into()),
    };
    let b = RunKey::Page {
        page,
        item: "stray-item".into(),
        semester: Some("AP1".into()),
    };
    assert_eq!(a, b);
    assert_eq!(a.cmp(&b), Ordering::Equal);
    assert_eq!(hash_of(&a), hash_of(&b));
    assert_eq!(a.to_string(), "coursepage_course/CSE1001/AP202601/1/AP1");
    assert_eq!(a.to_string(), b.to_string());

    let c = RunKey::Page {
        page: PageId::CoursePageCourse {
            course_id: "CSE1001".into(),
            class_id: Some("AP202601".into()),
            insights: false,
        },
        item: String::new(),
        semester: Some("AP1".into()),
    };
    assert_ne!(a, c);
    let detail_b = RunKey::Page {
        page: PageId::AttendanceDetail,
        item: "CSE1002.TH".into(),
        semester: Some("AP1".into()),
    };
    assert_ne!(detail, detail_b);
}

#[test]
fn lane_handoff_cooldown_late_finish_and_stale_drop() {
    let mut q = Q::default();
    let (a, first) = q.start(ap1(PageId::Attendance));
    assert_eq!(first, vec![QueueEffect::Go(a)]);
    let (b, second) = q.start(ap1(PageId::Marks));
    assert!(!second.iter().any(|e| matches!(e, QueueEffect::Go(_))));
    assert_eq!(
        (logs(&second), q.0.running_pages()),
        (vec!["queued marks".into()], vec!["attendance".into()])
    );

    let done = q.on(
        finished(a, ap1(PageId::Attendance), Outcome::Succeeded),
        1_000,
    );
    assert!(done.contains(&QueueEffect::Go(b)));
    assert_eq!(
        (logs(&done), q.0.running_pages()),
        (vec!["started marks".into()], vec!["marks".into()])
    );

    // Cooldown remembers prior success across a later failure; failure with no prior success leaves none.
    let att = ap1(PageId::Attendance);
    assert!(q.0.succeeded_within(&att, 60_000, 2_000));
    let (a2, _) = q.start_at(att.clone(), 2_000, false, true);
    q.on(finished(b, ap1(PageId::Marks), Outcome::Failed), 2_000);
    assert_eq!(q.0.slots.get(&ap1(PageId::Marks)), None);
    q.on(finished(a2, att.clone(), Outcome::Failed), 3_000);
    assert_eq!(
        q.0.slots.get(&att),
        Some(&Slot::Cooldown {
            succeeded_at: 1_000
        })
    );

    // Late finish of an older ticket after CancelAll does not disturb a newer run.
    let marks = ap1(PageId::Marks);
    let (old, _) = q.start(marks.clone());
    q.on(QueueEvent::CancelAll, 3_000);
    let (fresh, _) = q.start(marks.clone());
    q.on(finished(old, marks.clone(), Outcome::Failed), 3_000);
    assert_eq!(q.0.active(&marks).map(|t| t.id), Some(fresh));

    // Leaving a page immediately drops its stale automatic run; backwards clock jump drops only
    // off-screen cached automatic runs (leaving user/uncached/on-screen intact).
    let mut dq = Q::default();
    dq.start_at(ap1(PageId::Profile), 10_000, false, true);
    dq.on(shown("marks", true), 10_000);
    let (marks_id, _) = dq.start_at(ap1(PageId::Marks), 10_000, false, true);
    assert!(
        !dq.on(fetched(100), 30_000)
            .iter()
            .any(|e| matches!(e, QueueEffect::Drop(_)))
    );
    let left = dq.on(shown("marks", false), 30_000);
    assert!(left.contains(&QueueEffect::Drop(marks_id)));
    assert_eq!(logs(&left), ["dropped marks"]);

    let (auto_cached, _) = dq.start_at(ap1(PageId::Marks), 30_000, false, true);
    let (user_run, _) = dq.start_at(ap1(PageId::Exams), 30_000, true, true);
    let (uncached, _) = dq.start_at(ap1(PageId::Timetable), 30_000, false, false);
    dq.on(shown("grades", true), 30_000);
    let (on_screen, _) = dq.start_at(ap1(PageId::Grades), 30_000, false, true);
    let jumped = dq.on(fetched(100), 29_999);
    assert!(jumped.contains(&QueueEffect::Drop(auto_cached)));
    assert!(!jumped.contains(&QueueEffect::Drop(user_run)));
    assert!(!jumped.contains(&QueueEffect::Drop(uncached)));
    assert!(!jumped.contains(&QueueEffect::Drop(on_screen)));
}

#[test]
fn priority_formula_ordering_waiters_age_and_ties() {
    let mut q = Q::default();
    q.start(ap1(PageId::Profile));
    let (_, queued) = q.start_with(
        ap1(PageId::Marks),
        1_000,
        RunSource::Sweep,
        false,
        false,
        None,
    );
    let ticket = q.0.active(&ap1(PageId::Marks)).unwrap().clone();
    assert_eq!(priority(&ticket, &q.0, 1_000, CONFIG), 60);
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
    assert!(fields.contains(&("priority", "60".into())));
    assert!(fields.contains(&("waiters", "1".into())));
    assert!(fields.contains(&("source", "sweep".into())));

    q.on(shown("marks", true), 1_000);
    assert_eq!(priority(&ticket, &q.0, 1_000, CONFIG), 360);
    assert_eq!(priority(&ticket, &q.0, 11_000, CONFIG), 370);
    assert_eq!(
        priority(&ticket, &q.0, 1_000 + 10_000_000, CONFIG),
        360 + MAX_AGE_BONUS
    );

    let mut custom = ticket.clone();
    custom.priority = Some(500);
    assert_eq!(priority(&custom, &q.0, 1_000, CONFIG), 820);

    // User ask beats max-aged on-screen automatic run with many waiters.
    let auto_max = Ticket {
        source: RunSource::Screen,
        waiters: 10,
        ..ticket
    };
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

    // Source hierarchy, join/leave waiter adjustments, age overtaking, and deterministic ties.
    let mut oq = Q::default();
    oq.start(ap1(PageId::Profile));
    let (bg, _) = oq.start_with(
        ap1(PageId::Grades),
        0,
        RunSource::Background,
        false,
        false,
        None,
    );
    let (hist, _) = oq.start_with(
        ap1(PageId::AttendanceDetail),
        0,
        RunSource::History,
        false,
        false,
        None,
    );
    let (sweep, _) = oq.start_with(ap1(PageId::Exams), 0, RunSource::Sweep, false, false, None);
    let (sync, _) = oq.start_with(
        ap1(PageId::Timetable),
        0,
        RunSource::Sync,
        false,
        false,
        None,
    );
    let (screen, _) = oq.start_with(ap1(PageId::Marks), 0, RunSource::Screen, false, false, None);
    let ids = |queue: &FetchQueue, now: i64| {
        queue
            .waiting(now, CONFIG)
            .into_iter()
            .map(|t| t.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&oq.0, 0), vec![screen, sync, sweep, hist, bg]);

    for _ in 0..2 {
        oq.on(
            QueueEvent::Join {
                key: ap1(PageId::Exams),
                source: RunSource::Sweep,
                priority: None,
                user: false,
            },
            0,
        );
    }
    assert_eq!(ids(&oq.0, 0)[..2], [screen, sweep]);
    for tid in [sweep, sweep, sweep + 999] {
        oq.on(
            QueueEvent::Leave {
                ticket_id: tid,
                key: ap1(PageId::Exams),
            },
            0,
        );
    }
    assert_eq!(oq.0.active(&ap1(PageId::Exams)).unwrap().waiters, 1);
    assert_eq!(ids(&oq.0, 0), vec![screen, sync, sweep, hist, bg]);

    let (fresh_screen, _) = oq.start_with(
        ap1(PageId::Attendance),
        150_000,
        RunSource::Screen,
        false,
        false,
        None,
    );
    let aged = ids(&oq.0, 150_000);
    assert!(
        aged.iter().position(|&id| id == bg).unwrap()
            < aged.iter().position(|&id| id == fresh_screen).unwrap()
    );

    // Equal priority breaks by oldest `at`, then lowest `id`.
    let mut tq = Q::default();
    tq.start(ap1(PageId::Profile));
    let (newer_low, _) = tq.start_with(
        ap1(PageId::Marks),
        500,
        RunSource::Screen,
        false,
        false,
        None,
    );
    let (older_high, _) = tq.start_with(
        ap1(PageId::Exams),
        100,
        RunSource::Screen,
        false,
        false,
        None,
    );
    let (same_a, _) = tq.start_with(
        ap1(PageId::Timetable),
        500,
        RunSource::Screen,
        false,
        false,
        None,
    );
    let (same_b, _) = tq.start_with(
        ap1(PageId::Grades),
        500,
        RunSource::Screen,
        false,
        false,
        None,
    );
    assert_eq!(ids(&tq.0, 500), vec![older_high, newer_low, same_a, same_b]);
}

#[test]
fn aimd_lanes_halve_on_network_or_slow_and_recover_one_by_one() {
    let aimd = QueueConfig {
        fetch_lanes: 10,
        lanes_min: 2,
        lanes_max: 40,
        ..CONFIG
    };
    let marks = ap1(PageId::Marks);
    let mut q = Q::default();
    let ended = |q: &mut Q, key: RunKey, outcome: Outcome, cfg: QueueConfig| {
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
        q.on_with(QueueEvent::Start(ticket), 0, cfg);
        q.on_with(finished(id, key, outcome), 0, cfg);
        q.0.lanes
    };

    q.on_with(shown("marks", true), 0, aimd);
    assert_eq!(q.0.lanes, 10);
    assert_eq!(ended(&mut q, marks.clone(), Outcome::Offline, aimd), 5);
    assert!(logs(&q.on_with(shown("marks", true), 0, aimd)).is_empty());
    assert_eq!(ended(&mut q, marks.clone(), Outcome::Offline, aimd), 2);
    assert_eq!(ended(&mut q, marks.clone(), Outcome::Offline, aimd), 2);
    assert_eq!(ended(&mut q, marks.clone(), Outcome::Succeeded, aimd), 2);
    assert_eq!(ended(&mut q, RunKey::FetchAll, Outcome::Offline, aimd), 2);

    let more = q.on_with(fetched(100), 0, aimd);
    assert_eq!((q.0.lanes, logs(&more)), (3, vec!["lanes null".into()]));
    for _ in 0..50 {
        q.on_with(fetched(100), 0, aimd);
    }
    assert_eq!(q.0.lanes, 40);
    q.on_with(fetched(9_000), 0, aimd);
    assert_eq!(q.0.lanes, 20);
    q.on_with(fetched(100), 0, aimd);
    assert_eq!(q.0.lanes, 21);

    q.on_with(QueueEvent::CancelAll, 0, aimd);
    q.on_with(shown("marks", true), 0, aimd);
    assert_eq!(q.0.lanes, 10);
    q.on_with(
        shown("marks", true),
        0,
        QueueConfig {
            fetch_lanes: 6,
            ..aimd
        },
    );
    assert_eq!(q.0.lanes, 6);
}
