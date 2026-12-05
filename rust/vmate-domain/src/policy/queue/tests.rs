//! The fetch queue's decisions, event by event, and how a [`RunKey`] prints.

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

#[test]
fn run_key_display_matches_old_strings() {
    let detail = RunKey::Page {
        page: PageId::AttendanceDetail,
        item: "CSE1001.TH".into(),
        semester: Some("AP1".into()),
    };
    let calendar = RunKey::Calendar {
        semester: "AP1".into(),
    };
    for (key, shown, lane) in [
        (ap1(PageId::Attendance), "attendance//AP1", true),
        (page_key(PageId::Marks, None), "marks//null", true),
        (detail, "attendance_detail/CSE1001.TH/AP1", true),
        (
            RunKey::Semesters { semester: None },
            "semesters//null",
            true,
        ),
        (calendar, "calendar/AP1", true),
        (RunKey::Sweep, "sweep", false),
        (RunKey::Proof, "proof", false),
        (RunKey::FetchAll, "fetch_all", false),
    ] {
        assert_eq!(key.to_string(), shown);
        assert_eq!(key.uses_lane(), lane, "{shown}");
    }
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
        outcome: if succeeded {
            Outcome::Succeeded
        } else {
            Outcome::Failed
        },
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
        !q.on(fetched(100), 20_000)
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

    q.on(finished(blocker, ap1(PageId::Profile), true), 150_000);

    // 4) Deterministic ties: equal priority breaks by oldest (`at`), then lowest `id`.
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
        outcome: if offline {
            Outcome::Offline
        } else {
            Outcome::Succeeded
        },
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
    let more = q.on_with(fetched(100), 0, aimd);
    assert_eq!(q.0.lanes, 3);
    assert_eq!(logs(&more), ["lanes null"]);
    for _ in 0..50 {
        q.on_with(fetched(100), 0, aimd);
    }
    assert_eq!(q.0.lanes, 40);
    // A slow one halves it too.
    q.on_with(fetched(9_000), 0, aimd);
    assert_eq!(q.0.lanes, 20);
    q.on_with(fetched(100), 0, aimd);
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
fn course_page_course_run_key_ignores_item_for_eq_hash_ord_and_display() {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};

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
    let empty_item = RunKey::Page {
        page: page.clone(),
        item: String::new(),
        semester: Some("AP1".into()),
    };
    let stray_item = RunKey::Page {
        page,
        item: "stray-item".into(),
        semester: Some("AP1".into()),
    };

    assert_eq!(empty_item, stray_item);
    assert_eq!(empty_item.cmp(&stray_item), Ordering::Equal);
    assert_eq!(hash_of(&empty_item), hash_of(&stray_item));
    assert_eq!(empty_item.to_string(), stray_item.to_string());
    assert_eq!(
        empty_item.to_string(),
        "coursepage_course/CSE1001/AP202601/1/AP1"
    );

    // Distinct CoursePageCourse fields remain distinct keys.
    let other_course = RunKey::Page {
        page: PageId::CoursePageCourse {
            course_id: "CSE1001".into(),
            class_id: Some("AP202601".into()),
            insights: false,
        },
        item: String::new(),
        semester: Some("AP1".into()),
    };
    assert_ne!(empty_item, other_course);
    assert_ne!(empty_item.cmp(&other_course), Ordering::Equal);

    // Non-CoursePageCourse pages still distinguish `item`.
    let detail_a = RunKey::Page {
        page: PageId::AttendanceDetail,
        item: "CSE1001.TH".into(),
        semester: Some("AP1".into()),
    };
    let detail_b = RunKey::Page {
        page: PageId::AttendanceDetail,
        item: "CSE1002.TH".into(),
        semester: Some("AP1".into()),
    };
    assert_ne!(detail_a, detail_b);
}

#[test]
fn backwards_clock_jump_drops_only_offscreen_cached_automatic_tickets() {
    let mut q = Q::default();
    q.start_at(ap1(PageId::Profile), 10_000, false, true); // holds the 1 lane

    // Off-screen, cached, automatic: dropped immediately when clock jumps backwards (`now < at`).
    let (auto_cached, _) = q.start_at(ap1(PageId::Marks), 10_000, false, true);
    // User-requested: kept despite backwards jump.
    let (user_run, _) = q.start_at(ap1(PageId::Exams), 10_000, true, true);
    // Uncached: kept despite backwards jump.
    let (uncached, _) = q.start_at(ap1(PageId::Timetable), 10_000, false, false);
    // On-screen: kept despite backwards jump.
    q.on(shown("grades", true), 10_000);
    let (on_screen, _) = q.start_at(ap1(PageId::Grades), 10_000, false, true);

    let effects = q.on(fetched(100), 9_999);
    assert!(effects.contains(&QueueEffect::Drop(auto_cached)));
    assert!(!effects.contains(&QueueEffect::Drop(user_run)));
    assert!(!effects.contains(&QueueEffect::Drop(uncached)));
    assert!(!effects.contains(&QueueEffect::Drop(on_screen)));
    assert!(q.0.active(&ap1(PageId::Marks)).is_none());
    assert_eq!(
        q.0.active(&ap1(PageId::Exams)).map(|t| t.id),
        Some(user_run)
    );
    assert_eq!(
        q.0.active(&ap1(PageId::Timetable)).map(|t| t.id),
        Some(uncached)
    );
    assert_eq!(
        q.0.active(&ap1(PageId::Grades)).map(|t| t.id),
        Some(on_screen)
    );
}
