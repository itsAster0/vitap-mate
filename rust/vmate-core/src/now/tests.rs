use super::*;
use vtop_analytics::outing::{OutingKind, OutingWhen};

/// 2026-10-01, a Thursday.
const D: i32 = 20_727;

fn class(start: i32, name: &str) -> ClassSlot {
    ClassSlot {
        day: 3,
        start,
        end: start + 50,
        code: name.to_uppercase(),
        name: name.into(),
        kind: ClassKind::Theory,
        room: "204".into(),
        block: "AB1".into(),
        slot: "A1".into(),
        faculty: String::new(),
        credits: None,
    }
}

fn paper(name: &str, day: i32, start: Option<i32>) -> ScheduledPaper {
    ScheduledPaper {
        key: format!("{name}.theory"),
        code: name.into(),
        name: name.into(),
        kind: ClassKind::Theory,
        course_type: "ETH".into(),
        slot: "A1".into(),
        day: Some(day),
        start,
        end: start.map(|s| s + 90),
        reporting: start.map(|s| s - 20),
        session: None,
        venue: Some("AB1-204".into()),
        seat: None,
        seat_no: None,
    }
}

fn inputs() -> Inputs {
    Inputs {
        days: Some(vec![
            (D, vec![class(540, "Maths"), class(600, "Physics")]),
            (D + 1, vec![class(480, "Biology")]),
        ]),
        exams: Some(vec![ExamGroup {
            name: "CAT-I".into(),
            papers: vec![paper("Chem", D, Some(840)), paper("Art", D + 2, None)],
        }]),
        attendance: HashMap::new(),
        settings: Settings {
            live_updates: true,
            class_mode: true,
            ..Settings::default()
        },
        mess_menu: true,
    }
}

#[test]
fn a_class_on_now_shows_live_silences_and_wakes_on_the_tick() {
    let now = now_of(at(D, 560), &inputs());
    assert_eq!((now.today, now.minute), (D, 560));
    let ClassUp::Up {
        day,
        slot,
        on_now,
        classes,
    } = now.class_up
    else {
        panic!("no class up");
    };
    assert_eq!(
        (day, slot.name.as_str(), on_now, classes.len()),
        (D, "Maths", true, 2)
    );
    let live = now.live_class.unwrap();
    assert_eq!(
        (live.on_now, live.then.unwrap().name),
        (true, "Physics".to_owned())
    );
    assert_eq!((live.from_ms, live.to_ms), (at(D, 540), at(D, 590)));
    assert_eq!(now.quiet.as_deref(), Some("Maths"));
    assert_eq!(now.tab, NowTab::Menu);
    assert_eq!(now.wake_at_ms, Some(at(D, 565)));
    let ahead = now.papers_ahead.unwrap();
    assert_eq!(ahead.iter().map(|p| p.day).collect::<Vec<_>>(), [D, D + 2]);
}

#[test]
fn an_exam_takes_over_from_an_hour_before_and_in_class_from_reporting() {
    let now = now_of(at(D, 800), &inputs());
    let exam = now.exam_now.unwrap();
    assert_eq!((exam.from_ms, exam.paper.end), (at(D, 780), Some(930)));
    assert_eq!(now.live_class, None);
    assert_eq!(now.tab, NowTab::Exams);
    assert_eq!(now.quiet, None);
    assert_eq!(now.wake_at_ms, Some(at(D, 805)));
    assert_eq!(
        now_of(at(D, 825), &inputs()).quiet.as_deref(),
        Some("CAT-I, Chem")
    );
    // 20 minutes into the paper the tab is back to the mess; lunch is on.
    let lunch = now_of(at(D, 860), &inputs());
    assert_eq!(lunch.tab, NowTab::Menu);
    assert_eq!(
        now_of(at(D, 730), &inputs()).tab,
        NowTab::Meal { meal: Meal::Lunch }
    );
    // Without a mess menu the tab stays the Mess screen, which asks for one.
    let no_menu = Inputs {
        mess_menu: false,
        ..inputs()
    };
    assert_eq!(now_of(at(D, 730), &no_menu).tab, NowTab::Menu);
}

#[test]
fn after_the_last_class_the_next_day_is_up_and_breakfast_is_tomorrow() {
    let now = now_of(at(D, 1300), &inputs());
    let ClassUp::Up { day, on_now, .. } = now.class_up else {
        panic!("no class up");
    };
    assert_eq!((day, on_now), (D + 1, false));
    assert_eq!(
        (now.meal.meal, now.meal.day, now.meal.started),
        (Meal::Breakfast, D + 1, false)
    );
    // The live update wakes 30 minutes before tomorrow's first class.
    assert_eq!(now.wake_at_ms, Some(at(D + 1, 450)));
    let empty = Inputs {
        days: None,
        exams: None,
        ..inputs()
    };
    assert_eq!(now_of(at(D, 600), &empty).class_up, ClassUp::NoTimetable);
}

#[test]
fn outings_show_while_pending_and_once_decided() {
    let request = |key: &str, standing, highlight: Option<&str>| OutingRequest {
        key: key.into(),
        kind: OutingKind::General,
        place: "Vijayawada".into(),
        purpose: String::new(),
        status: String::new(),
        standing,
        status_label: String::new(),
        when: vec![OutingWhen {
            label: None,
            text: "Sat".into(),
        }],
        highlight: highlight.map(str::to_owned),
        pass_id: None,
        cancel_id: None,
    };
    let (first, seen) = outing_updates(
        None,
        vec![
            request("1", OutingStanding::Pending, Some("TOMORROW")),
            request("2", OutingStanding::Pending, None),
        ],
        true,
    );
    assert!(
        matches!(&first[..], [OutingUpdate::Show { key, .. }, OutingUpdate::Hide { .. }] if key == "general.1")
    );
    let (next, _) = outing_updates(
        Some(seen.clone()),
        vec![request("1", OutingStanding::Approved, Some("TOMORROW"))],
        true,
    );
    assert!(
        matches!(&next[..], [OutingUpdate::Show { .. }, OutingUpdate::Hide { key }] if key == "general.2")
    );

    // Outing Live updates off: every one goes, also one just decided, and the look is kept.
    let (off, kept) = outing_updates(
        Some(seen),
        vec![request("1", OutingStanding::Approved, Some("TOMORROW"))],
        false,
    );
    let hidden: Vec<&str> = off
        .iter()
        .map(|u| match u {
            OutingUpdate::Hide { key } => key.as_str(),
            OutingUpdate::Show { .. } => panic!("shown while off"),
        })
        .collect();
    assert_eq!(hidden, ["general.1", "general.2"]);
    // On again, the outcome seen while off isn't replayed.
    let (again, _) = outing_updates(
        Some(kept),
        vec![request("1", OutingStanding::Approved, Some("TOMORROW"))],
        true,
    );
    assert!(again.is_empty());
}

fn with_live_off(off: &[LiveUpdateKind]) -> Inputs {
    let base = inputs();
    Inputs {
        settings: Settings {
            live_updates_off: off.to_vec(),
            ..base.settings.clone()
        },
        ..base
    }
}

#[test]
fn class_live_updates_off_keeps_exams_in_class_and_the_tab() {
    let off = with_live_off(&[LiveUpdateKind::Timetable]);
    // Mid-class: no class update, but In class still silences and wakes at the class's end.
    let now = now_of(at(D, 560), &off);
    assert_eq!(now.live_class, None);
    assert!(matches!(now.class_up, ClassUp::Up { on_now: true, .. }));
    assert_eq!(now.quiet.as_deref(), Some("Maths"));
    assert_eq!(now.wake_at_ms, Some(at(D, 590)));
    // Without In class, the next wake is the exam's hour before, not the class tick.
    let no_quiet = Inputs {
        settings: Settings {
            class_mode: false,
            ..off.settings.clone()
        },
        ..with_live_off(&[LiveUpdateKind::Timetable])
    };
    assert_eq!(now_of(at(D, 560), &no_quiet).wake_at_ms, Some(at(D, 780)));
    // The exam still shows, with its tab.
    let exam = now_of(at(D, 800), &off);
    assert!(exam.exam_now.is_some());
    assert_eq!(exam.tab, NowTab::Exams);
    assert_eq!(exam.wake_at_ms, Some(at(D, 805)));
}

#[test]
fn exam_live_updates_off_hands_the_paper_time_back_to_classes() {
    let off = with_live_off(&[LiveUpdateKind::Exams]);
    let now = now_of(at(D, 800), &off);
    assert_eq!(now.exam_now, None);
    // The tab and papers ahead don't depend on Live updates.
    assert_eq!(now.tab, NowTab::Exams);
    assert!(now.papers_ahead.is_some());
    // No paper wake: the next is tomorrow's class, 30 minutes before.
    let none_quiet = Inputs {
        settings: Settings {
            class_mode: false,
            ..off.settings.clone()
        },
        ..with_live_off(&[LiveUpdateKind::Exams])
    };
    assert_eq!(
        now_of(at(D, 800), &none_quiet).wake_at_ms,
        Some(at(D + 1, 450))
    );
    // Before the paper the class shows as ever, and its wake stays.
    let class = now_of(at(D, 560), &none_quiet);
    assert!(class.live_class.is_some());
    assert_eq!(class.wake_at_ms, Some(at(D, 565)));
}

#[test]
fn every_kind_off_wakes_only_for_in_class() {
    let all = with_live_off(&LiveUpdateKind::ALL);
    let now = now_of(at(D, 560), &all);
    assert_eq!(
        (now.live_class.is_none(), now.exam_now.is_none()),
        (true, true)
    );
    assert_eq!(now.wake_at_ms, Some(at(D, 590)));
    let quiet_off = Inputs {
        settings: Settings {
            class_mode: false,
            ..all.settings.clone()
        },
        ..with_live_off(&LiveUpdateKind::ALL)
    };
    assert_eq!(now_of(at(D, 560), &quiet_off).wake_at_ms, None);
}

#[test]
fn calendar_events_join_runs_of_marked_days() {
    let marked = vec![
        (
            D,
            CalendarMark::Exam,
            "CAT-I".to_owned(),
            "CAT-I".to_owned(),
        ),
        (
            D + 1,
            CalendarMark::Exam,
            "CAT-I".to_owned(),
            "CAT-I".to_owned(),
        ),
        (
            D + 3,
            CalendarMark::Holiday,
            String::new(),
            "Holiday".to_owned(),
        ),
        (D + 4, CalendarMark::Classes, String::new(), String::new()),
    ];
    let events = calendar_events(&inputs().days.unwrap(), &inputs().exams.unwrap(), marked);
    let keys: Vec<&str> = events.iter().map(|e| e.key.as_str()).collect();
    assert_eq!(
        keys,
        [
            "class.20727.540.MATHS",
            "class.20727.600.PHYSICS",
            "class.20728.480.BIOLOGY",
            "exam.CAT-I.Chem.theory",
            "exam.CAT-I.Art.theory",
            "day.20727",
            "day.20730"
        ]
    );
    assert_eq!(events[3].description, "Reporting 13:40 · A1 · Chem");
    assert!(events[4].all_day);
    assert_eq!((events[5].end - events[5].start) / DAY_MS, 2);
    assert_eq!(events[6].title, "Holiday");
}
