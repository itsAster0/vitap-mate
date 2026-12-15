use std::collections::HashMap;

use vtop_proto::types::{AttendanceData, FullAttendanceData, TimetableData};

use super::attendance::{counted_total, course_sessions, standing};
use super::*;
use ClassStatus::{Absent as A, OnDuty as OD, Present as P};

fn record(course_type: &str, attended: &str, total: &str, percent: &str) -> raw::AttendanceRecord {
    raw::AttendanceRecord {
        serial: "1".into(),
        category: "Program Core".into(),
        course_name: "SWE1002 - Principles of Software Engineering - Embedded Lab".into(),
        course_code: "AP2025262000671 - L10+L11 - 409".into(),
        course_type: course_type.into(),
        faculty_detail: "SHARMILA SHAIK - SCOPE".into(),
        classes_attended: attended.into(),
        total_classes: total.into(),
        attendance_percentage: percent.into(),
        attendence_fat_cat: "-".into(),
        debar_status: "-".into(),
        course_id: "AM_SWE1002_00200".into(),
    }
}

fn courses(records: Vec<raw::AttendanceRecord>) -> Vec<AttendanceCourse> {
    Attendance::from(AttendanceData {
        records,
        semester_id: "AP2025262".into(),
        update_time: 1,
    })
    .courses
}

fn slot_of(code: &str, day: i32, start: i32, kind: ClassKind, name: &str) -> ClassSlot {
    ClassSlot {
        day,
        start,
        end: start + 50,
        code: code.into(),
        name: String::new(),
        kind,
        room: String::new(),
        block: String::new(),
        slot: name.into(),
        faculty: String::new(),
        credits: None,
    }
}

fn synthetic_course(attended: i32, total: i32, counted: i32, kind: ClassKind) -> AttendanceCourse {
    let lab = kind == ClassKind::Lab;
    let (sessions_attended, sessions_held, sessions_unposted) =
        course_sessions(attended, total, counted, lab);
    AttendanceCourse {
        key: format!("CSE1001.{}", if lab { "lab" } else { "theory" }),
        course_id: "AP2026".into(),
        course_type: if lab { "ELA" } else { "ETH" }.into(),
        code: "CSE1001".into(),
        name: "Course".into(),
        kind,
        category: "PC".into(),
        faculty: "Faculty".into(),
        attended,
        total,
        counted,
        sessions_attended,
        sessions_held,
        sessions_unposted,
        percent: 0.0,
        reported_percent: None,
        safe: true,
        can_skip: 0,
        must_attend: 0,
        advice: String::new(),
        debarred: false,
        debar: None,
        debar_line: None,
        raw_debar_status: String::new(),
    }
}

/// A history of `statuses`, newest first, one class a day.
fn detail(statuses: &[Option<ClassStatus>]) -> AttendanceDetail {
    let records = statuses
        .iter()
        .enumerate()
        .map(|(i, status)| raw::FullAttendanceRecord {
            serial: "1".into(),
            date: format!("{:02}-11-2025", 20 - i),
            slot: "A1".into(),
            day_time: "WED / 08:00-08:50".into(),
            status: match status {
                Some(P) => "Present",
                Some(OD) => "On Duty",
                Some(A) => "Absent",
                Some(ClassStatus::Other) => "Cancelled",
                None => "Not Posted",
            }
            .into(),
            remark: String::new(),
        })
        .collect();
    AttendanceDetail::new(
        courses(vec![record("ETH", "4", "5", "80%")]).remove(0),
        FullAttendanceData {
            records,
            semester_id: "AP2025262".into(),
            update_time: 9,
            course_id: "AM_SWE1002_00200".into(),
            course_type: "ETH".into(),
        },
        Vec::new(),
    )
}

fn day_of(i: usize) -> i32 {
    history_day(&format!("{:02}-11-2025", 20 - i)).unwrap()
}

#[test]
fn parsing_names_times_and_epoch_days() {
    let s1 = Semester::new("AP1".into(), "Winter Semester 2024-25 Freshers".into());
    assert_eq!(
        (s1.season.as_str(), s1.year.as_str(), s1.note.as_str()),
        ("Winter", "2024-25", "Freshers")
    );
    let s2 = Semester::new("AP2".into(), "FALL SEMESTER 2026-27".into());
    assert_eq!(
        (s2.season.as_str(), s2.year.as_str(), s2.note.as_str()),
        ("Fall", "2026-27", "")
    );
    let s3 = Semester::new("AP3".into(), "Special Course Weekend".into());
    assert_eq!(
        (s3.season.as_str(), s3.year.as_str()),
        ("Special Course Weekend", "")
    );

    for (full, expected) in [
        (
            "CSE2001 - Data Structures - Embedded Theory",
            ("CSE2001", "Data Structures"),
        ),
        (
            "MAT1001 - Calculus-I - Theory Only",
            ("MAT1001", "Calculus-I"),
        ),
        ("ENG1001 - English", ("ENG1001", "English")),
        ("Data Structures", ("X", "Data Structures")),
    ] {
        let (code, name) = split_course_name(full, "X");
        assert_eq!((code.as_str(), name.as_str()), expected);
    }

    assert_eq!(person_name("PRASHANTH KUMAR - SCOPE"), "Prashanth Kumar");
    assert_eq!(person_name("Dr. Md Rafi - SCOPE"), "Dr. Md Rafi");
    assert_eq!(
        (
            minutes("08:00"),
            minutes("2:05 PM"),
            minutes("12:10 am"),
            minutes("-")
        ),
        (Some(480), Some(845), Some(10), None)
    );

    for day in [-1, 0, 20_759, 20_762, 11_016] {
        assert_eq!(epoch_day(&dates::iso_date(i64::from(day))), Some(day));
    }
    assert_eq!(
        (
            dates::iso_date(0).as_str(),
            dates::iso_date(20_762).as_str(),
            dates::iso_date(-1).as_str(),
            epoch_day("2026-11-02"),
            epoch_day("2026-13-02"),
            dates::weekday(20_759).mon0()
        ),
        (
            "1970-01-01",
            "2026-11-05",
            "1969-12-31",
            Some(20_759),
            None,
            0
        )
    );
}

#[test]
fn standing_advice_lab_sessions_and_vtop_percentage() {
    for (att, total, expected_safe, expected_advice) in [
        (22, 24, true, "Can skip 5"),
        (6, 10, false, "Attend 6"),
        (3, 4, true, "Don't skip"),
        (0, 0, true, "No classes yet"),
    ] {
        let s = standing(att, total, None, false);
        assert_eq!(
            (s.safe, s.advice.as_str()),
            (expected_safe, expected_advice)
        );
    }

    // Labs count in 2-period sessions and name "lab"/"labs" in advice.
    let c = courses(vec![
        record("ELA", "18", "20", "90%"),
        record("ELA", "4", "6", "67%"),
        record("ETH", "18", "20", "90%"),
        record("ELA", "11", "14", "79%"),
        record("ETH", "11", "14", "79%"),
    ]);
    let advice: Vec<_> = c.iter().map(|course| course.advice.as_str()).collect();
    assert_eq!(
        advice,
        [
            "Can skip 2 labs",
            "Attend 1 lab",
            "Can skip 4",
            "Don't skip",
            "Don't skip"
        ]
    );
    assert_eq!(
        (
            c[3].kind,
            c[3].percent,
            c[3].key.as_str(),
            c[3].safe,
            c[3].must_attend
        ),
        (ClassKind::Lab, 79.0, "SWE1002.lab", true, 0)
    );
    assert_eq!(c[4].key, "SWE1002.theory");

    // VTOP reported percentage overrides counts (unposted lab sessions, 74% below line, 74.5 -> 75%).
    let lab = &courses(vec![record("ELA", "22", "32", "79%")])[0];
    assert_eq!(
        (
            lab.percent,
            lab.reported_percent,
            lab.counted,
            lab.safe,
            lab.must_attend,
            lab.advice.as_str()
        ),
        (79.0, Some(79.0), 28, true, 0, "Don't skip")
    );
    let omitted = &courses(vec![record("ETH", "3", "4", "")])[0];
    assert_eq!((omitted.percent, omitted.reported_percent), (75.0, None));
    let short = &courses(vec![record("ETH", "30", "40", "74%")])[0];
    assert!(!short.safe && short.must_attend >= 1 && short.advice.starts_with("Attend"));
    let rounded = standing(149, 200, Some(75.0), false);
    assert!(rounded.safe && rounded.must_attend == 0);

    // Held classes with 0 attended never read "No classes yet".
    for (kind, total) in [("ETH", "2"), ("ETH", "1"), ("ELA", "2"), ("ELA", "1")] {
        for percent in ["", "0", "0%"] {
            let course = courses(vec![record(kind, "0", total, percent)]).remove(0);
            assert!(
                course.counted > 0 && course.advice.starts_with("Attend"),
                "{kind} {total} {percent}"
            );
        }
    }
    assert_eq!(
        courses(vec![record("ETH", "0", "0", "")])[0].advice,
        "No classes yet"
    );
}

#[test]
fn counted_total_and_session_halving() {
    for (att, total, reported, expected) in [
        (44, 57, Some(79.0), 56),
        (33, 44, Some(77.0), 43),
        (16, 26, Some(67.0), 24),
        (0, 10, Some(0.0), 10),
        (5, 10, Some(99.0), 10),
        (5, 10, None, 10),
        (31, 34, Some(92.0), 34),
        (35, 41, Some(86.0), 41),
    ] {
        assert_eq!(counted_total(att, total, reported), expected);
    }

    assert_eq!(course_sessions(5, 7, 7, false), (5, 7, 0));
    assert_eq!(course_sessions(5, 7, 7, true), (2, 4, 0));
    assert_eq!(course_sessions(6, 8, 8, true), (3, 4, 0));
    assert_eq!(course_sessions(0, 0, 0, true), (0, 0, 0));
    assert_eq!(course_sessions(6, 10, 8, true), (3, 4, 1));
}

#[test]
fn debar_parse_and_line_formatting() {
    let d1 = Debar::parse("CAT - II : Debarred & Permitted").unwrap();
    assert_eq!(
        (d1.exam.as_deref(), d1.permitted, d1.next_exam.as_deref()),
        (Some("CAT-II"), true, Some("FAT"))
    );
    let d2 = Debar::parse("FAT : Debarred").unwrap();
    assert_eq!(
        (d2.exam.as_deref(), d2.permitted, d2.next_exam),
        (Some("FAT"), false, None)
    );
    assert_eq!(Debar::parse("Debarred").unwrap().exam, None);
    assert_eq!(Debar::parse(" : Debarred").unwrap().exam, None);
    assert_eq!(Debar::parse("-"), None);

    let debarred = |status: &str, percent: &str| {
        let mut r = record("ETH", "6", "9", percent);
        r.debar_status = status.into();
        courses(vec![r]).remove(0)
    };
    let c = debarred(" CAT - II : Debarred & Permitted ", "67%");
    assert_eq!(
        (c.debar_line.as_deref(), c.raw_debar_status.as_str()),
        (
            Some("Debarred for CAT-II · Permitted · Clear for FAT after 3 more"),
            "CAT - II : Debarred & Permitted"
        )
    );
    assert_eq!(
        debarred("CAT - I : Debarred", "80%").debar_line.as_deref(),
        Some("Debarred for CAT-I · Clear for CAT-II")
    );
    let none = debarred("-", "67%");
    assert_eq!(
        (none.debar_line, none.raw_debar_status.as_str()),
        (None, "")
    );
    assert_eq!(debarred("  ", "67%").raw_debar_status, "");
}

#[test]
fn plans_count_classes_left_and_unposted_after_summary() {
    use crate::calendar::{SemesterCalendar, tests::fall_2026};
    let calendar = SemesterCalendar::of(&fall_2026());
    let slots = [
        slot_of("SWE1002", 0, 480, ClassKind::Theory, ""),
        slot_of("SWE1002", 3, 600, ClassKind::Theory, ""),
        slot_of("SWE1002", 1, 660, ClassKind::Lab, ""),
    ];

    // Thu 2026-11-05 09:00: Thu today + next Thu left before last class day (14 Nov).
    let theory = &courses(vec![record("ETH", "30", "40", "75%")])[0];
    let plans = attendance_plans(theory, &slots, &calendar, 20_762, 540, None);
    assert_eq!(plans.len(), 1);
    let plan = &plans[0];
    assert_eq!(
        (
            plan.until.as_deref(),
            plan.until_day,
            plan.upcoming,
            plan.unposted,
            plan.can_miss,
            plan.must_attend,
            plan.semester_over
        ),
        (None, 20_772, 2, 0, 0, Some(2), false)
    );
    assert_eq!(
        plan.days,
        vec![
            PlanDay {
                day: 20_762,
                classes: 1
            },
            PlanDay {
                day: 20_769,
                classes: 1
            }
        ]
    );
    assert!((plan.best_percent - 32.0 / 42.0 * 100.0).abs() < 1e-9);

    assert!(attendance_plans(theory, &slots, &calendar, 20_773, 0, None)[0].semester_over);

    // Labs stop at Lab FAT; unposted sessions still count.
    let lab = &courses(vec![record("ELA", "22", "32", "79%")])[0];
    let lp = &attendance_plans(lab, &slots, &calendar, 20_762, 540, None)[0];
    assert_eq!(
        (
            lp.attended,
            lp.held,
            lp.upcoming,
            lp.unposted,
            lp.can_miss,
            lp.must_attend
        ),
        (11, 14, 0, 2, 1, Some(1))
    );
    let short = &courses(vec![record("ETH", "10", "40", "25%")])[0];
    assert_eq!(
        attendance_plans(short, &slots, &calendar, 20_762, 540, None)[0].must_attend,
        None
    );

    // Classes held after VTOP's summary date count as unposted.
    let wed_thu = [
        slot_of("SWE1002", 2, 480, ClassKind::Theory, "A1"),
        slot_of("SWE1002", 3, 600, ClassKind::Theory, "B1"),
    ];
    let p1 = &attendance_plans(theory, &wed_thu, &calendar, 20_762, 540, Some(20_760))[0];
    assert_eq!((p1.unposted, p1.upcoming), (1, 3));
    assert_eq!(
        attendance_plans(theory, &wed_thu, &calendar, 20_762, 540, Some(20_762))[0].unposted,
        0
    );
    let p2 = &attendance_plans(theory, &wed_thu, &calendar, 20_762, 660, Some(20_760))[0];
    assert_eq!((p2.unposted, p2.upcoming), (2, 2));

    let fresh = &courses(vec![record("ETH", "0", "0", "0%")])[0];
    let first = calendar.first_class_day().unwrap();
    let p_none = &attendance_plans(fresh, &wed_thu, &calendar, 20_762, 660, None)[0];
    let p_first = &attendance_plans(fresh, &wed_thu, &calendar, 20_762, 660, Some(first - 1))[0];
    assert!(p_none.unposted > 0 && p_none.unposted == p_first.unposted);
    assert_eq!(
        attendance_plans(fresh, &wed_thu, &calendar, first - 1, 0, None)[0].unposted,
        0
    );
    let over = &attendance_plans(fresh, &wed_thu, &calendar, 20_773, 0, None)[0];
    assert_eq!((over.unposted, over.semester_over), (0, true));
}

#[test]
fn next_classes_plain_and_with_calendar() {
    use crate::calendar::{SemesterCalendar, tests::fall_2026};
    let calendar = SemesterCalendar::of(&fall_2026());
    let slots = [
        slot_of("LAB1", 1, 660, ClassKind::Lab, "L1+L2"),
        slot_of("THU1", 3, 600, ClassKind::Theory, "A1"),
        slot_of("MON1", 0, 480, ClassKind::Theory, "B1"),
    ];
    // Thursday 2026-11-05, 09:00 IST.
    let now = 20_762 * 86_400 + 9 * 3_600 - 330 * 60;
    let next = next_classes(&slots, now, 330, Some(&calendar));
    let found = |list: &[NextClass], code: &str, kind: ClassKind| {
        list.iter()
            .find(|c| c.code == code && c.kind == kind)
            .map(|c| (c.days_ahead, c.start))
    };
    assert_eq!(found(&next, "THU1", ClassKind::Theory), Some((0, 600)));
    assert_eq!(
        (
            found(&next, "LAB1", ClassKind::Lab),
            found(&next, "MON1", ClassKind::Theory)
        ),
        (None, None)
    );
    let plain = next_classes(&slots, now, 330, None);
    assert_eq!(found(&plain, "LAB1", ClassKind::Lab), Some((5, 660)));

    // Plain week wraps around to next week when today's slot has passed.
    let multi = [
        slot_of("CSE2001", 0, 480, ClassKind::Theory, ""),
        slot_of("CSE2001", 2, 600, ClassKind::Theory, ""),
        slot_of("CSE2001", 0, 840, ClassKind::Lab, ""),
        slot_of("MAT1001", 1, 540, ClassKind::Theory, ""),
    ];
    let monday_10am = 1_793_593_800;
    let list = next_classes(&multi, monday_10am, 330, None);
    assert_eq!(found(&list, "CSE2001", ClassKind::Lab), Some((0, 840)));
    assert_eq!(found(&list, "MAT1001", ClassKind::Theory), Some((1, 540)));
    assert_eq!(found(&list, "CSE2001", ClassKind::Theory), Some((2, 600)));
    assert_eq!(list[0].kind, ClassKind::Lab);
    let late = next_classes(&multi[..1], monday_10am, 330, None);
    assert_eq!((late[0].days_ahead, late[0].start), (7, 480));
}

#[test]
fn histories_posted_matching_order_and_streaks() {
    // fill_posted matches slots by day and slot/start time.
    let row = |day, slot: &str, start, status| AttendedClass {
        day,
        weekday: 0,
        slot: slot.into(),
        start: Some(start),
        end: None,
        status,
        remark: String::new(),
    };
    let mut days = timetable_days(
        &[
            slot_of("CSE1", 0, 480, ClassKind::Theory, "A1"),
            slot_of("CSE1", 0, 600, ClassKind::Theory, "TA1"),
        ],
        20_759,
        2,
        None,
    );
    let histories = HashMap::from([(
        ("CSE1".to_string(), ClassKind::Theory),
        vec![
            row(20_759, "TA1", 600, Some(A)),
            row(20_759, "A1", 480, Some(P)),
        ],
    )]);
    fill_posted(&mut days, &histories);
    let posted: Vec<_> = days[0].classes.iter().map(|c| c.posted).collect();
    assert_eq!(posted, [Some(P), Some(A)]);
    assert!(days[1].classes.is_empty());

    // history_in_sync & counted_through.
    let lab = courses(vec![record("ELA", "22", "32", "79%")]).remove(0);
    let mk = |status| AttendedClass {
        day: 0,
        weekday: 0,
        slot: String::new(),
        start: None,
        end: None,
        status,
        remark: String::new(),
    };
    let mut classes: Vec<_> = (0..11).map(|_| mk(Some(P))).collect();
    classes.extend((0..3).map(|_| mk(Some(A))));
    classes.extend((0..2).map(|_| mk(None)));
    assert!(history_in_sync(&lab, &classes));
    classes.pop();
    assert!(!history_in_sync(&lab, &classes));
    assert_eq!(counted_through(&lab, &classes), None);

    // sessions_in_sync: an odd period (21 of 31) is a row of its own.
    classes.push(mk(None));
    assert!(sessions_in_sync(&lab, &classes));
    let odd = courses(vec![record("ELA", "21", "31", "75%")]).remove(0);
    assert!(!history_in_sync(&odd, &classes));
    assert!(sessions_in_sync(&odd, &classes));
    // Two more periods in the summary are a session this history lacks.
    let ahead = courses(vec![record("ELA", "23", "31", "75%")]).remove(0);
    assert!(!sessions_in_sync(&ahead, &classes));
    classes.pop();
    assert!(!sessions_in_sync(&lab, &classes));

    // AttendanceDetail sorts newest-first, skips unparseable dates, parses times.
    let full_row = |date: &str, status: &str| raw::FullAttendanceRecord {
        serial: "1".into(),
        date: date.into(),
        slot: "L10+L11".into(),
        day_time: "WED / 11:00-12:40".into(),
        status: status.into(),
        remark: String::new(),
    };
    let d = AttendanceDetail::new(
        lab,
        FullAttendanceData {
            records: vec![
                full_row("12-11-2025", "Present"),
                full_row("19-11-2025", "Not Posted"),
                full_row("01-Jul-2026", "On Duty"),
                full_row("bad", "Absent"),
            ],
            semester_id: "AP2025262".into(),
            update_time: 9,
            course_id: "AM_SWE1002_00200".into(),
            course_type: "ELA".into(),
        },
        Vec::new(),
    );
    assert_eq!(
        d.classes
            .iter()
            .map(|c| (c.day, c.status))
            .collect::<Vec<_>>(),
        [(20_635, Some(OD)), (20_411, None), (20_404, Some(P))]
    );
    let last = &d.classes[2];
    assert_eq!(
        (last.weekday, last.start, last.end),
        (2, Some(660), Some(760))
    );

    // Detail counts, streak, last_missed, and longest_run (skipping Not Posted & Other).
    let d1 = detail(&[Some(P), Some(OD), Some(P), Some(A), Some(P), None]);
    assert_eq!(
        (d1.present, d1.on_duty, d1.absent, d1.streak, d1.last_missed),
        (3, 1, 1, 3, Some(day_of(3)))
    );
    let d2 = detail(&[None, Some(A), Some(P)]);
    assert_eq!((d2.streak, d2.last_missed), (0, Some(day_of(1))));
    assert_eq!(detail(&[Some(P)]).last_missed, None);
    assert_eq!(
        detail(&[Some(P), Some(ClassStatus::Other), Some(P), Some(A)]).streak,
        2
    );

    assert_eq!(
        longest_run(&[
            (4, Some(480), Some(P)),
            (1, Some(540), None),
            (3, Some(480), Some(A)),
            (2, Some(480), Some(OD)),
            (1, Some(480), Some(P)),
        ]),
        Some((2, 1, 2))
    );
    assert_eq!(
        longest_run(&[
            (1, Some(480), Some(P)),
            (2, Some(480), Some(ClassStatus::Other)),
            (3, Some(480), Some(OD)),
            (4, Some(480), Some(A)),
        ]),
        Some((2, 1, 3))
    );
    assert_eq!(longest_run(&[(1, None, Some(A)), (2, None, None)]), None);
}

#[test]
fn timetable_calendar_shaping_day_order_and_lab_merge() {
    use crate::calendar::{
        SemesterCalendar,
        tests::{entry, fall_2026},
    };
    let slots = [
        slot_of("CSE1001", 1, 600, ClassKind::Lab, ""),
        slot_of("CSE1001", 3, 480, ClassKind::Theory, ""),
        slot_of("CSE1001", 3, 840, ClassKind::Lab, ""),
        slot_of("MAT1001", 4, 480, ClassKind::Theory, ""),
        slot_of("MAT1001", 5, 600, ClassKind::Theory, ""),
    ];
    let calendar = SemesterCalendar::of(&fall_2026());
    let monday = epoch_day("2026-11-02").unwrap();
    let days = timetable_days(&slots, monday, 15, Some(&calendar));
    let on = |date: &str| &days[(epoch_day(date).unwrap() - monday) as usize];
    let states = |date: &str| on(date).classes.iter().map(|c| c.state).collect::<Vec<_>>();

    let mon = on("2026-11-02");
    assert_eq!(
        (mon.mark, mon.title.as_deref(), mon.holds_theory),
        (
            Some(CalendarMark::NoClasses),
            Some("No instructional day"),
            false
        )
    );
    assert_eq!(states("2026-11-03"), [ClassDay::LabFat]);
    assert_eq!(states("2026-11-05"), [ClassDay::Held, ClassDay::Off]);
    assert_eq!(on("2026-11-05").mark, Some(CalendarMark::LabFat));
    assert!(on("2026-11-05").holds_theory);
    let sat = on("2026-11-07");
    assert_eq!(
        (
            states("2026-11-07"),
            sat.mark,
            sat.title.as_deref(),
            sat.holds_theory
        ),
        (
            vec![ClassDay::Off],
            Some(CalendarMark::Holiday),
            Some("Deepavali"),
            false
        )
    );
    assert_eq!(states("2026-11-12"), [ClassDay::Held, ClassDay::Off]);
    assert_eq!(
        (
            on("2026-11-05").class_days_left,
            on("2026-11-14").class_days_left
        ),
        (4, 0)
    );
    assert!(on("2026-11-14").last_class_day && !on("2026-11-13").last_class_day);
    assert!(on("2026-11-12").classes[0].last_class);
    assert!(!on("2026-11-06").classes[0].last_class && on("2026-11-14").classes[0].last_class);
    assert_eq!(
        on("2026-11-05").upcoming_exam,
        Some(ExamStart {
            name: "FAT".into(),
            day: epoch_day("2026-11-16").unwrap()
        })
    );
    let exam = on("2026-11-16");
    assert_eq!(
        (
            exam.mark,
            exam.title.as_deref(),
            exam.classes.is_empty(),
            exam.holds_theory
        ),
        (Some(CalendarMark::Exam), Some("FAT"), true, false)
    );

    // Day-order swap applies on the named date and reverts outside the listed range.
    let order_cal = SemesterCalendar::of(&raw::AcademicCalendarData {
        entries: vec![
            entry("2026-11-13", "Instructional Day", "WorkingDay"),
            entry("2026-11-14", "Instructional Day", "Tuesday Day Order"),
            entry("2026-11-15", "Holiday", "Holiday"),
        ],
        semester_id: "S".into(),
        update_time: 1,
    });
    let order_slots = [
        slot_of("PHY1001", 1, 540, ClassKind::Theory, ""),
        slot_of("MAT1001", 5, 600, ClassKind::Theory, ""),
    ];
    let saturday = epoch_day("2026-11-14").unwrap();
    let swapped = timetable_days(&order_slots, saturday, 1, Some(&order_cal));
    assert_eq!(
        (
            swapped[0].classes.len(),
            swapped[0].classes[0].slot.code.as_str(),
            swapped[0].classes[0].state,
            swapped[0].title.as_deref()
        ),
        (1, "PHY1001", ClassDay::Held, Some("Tuesday Day Order"))
    );
    let later = timetable_days(&order_slots, saturday + 7, 1, Some(&order_cal));
    assert_eq!(
        (later[0].classes[0].slot.code.as_str(), later[0].mark),
        ("MAT1001", None)
    );

    // Adjacent lab slots merge and sort by day/start.
    let mk_slot = |day: &str, slot: &str, start: &str, end: &str, kind| raw::TimetableSlot {
        serial: "1".into(),
        day: day.into(),
        slot: slot.into(),
        course_code: "CSE2001".into(),
        course_type: "ELA".into(),
        room_no: "107".into(),
        block: "AB1".into(),
        start_time: start.into(),
        end_time: end.into(),
        name: "Data Structures".into(),
        kind,
        faculty: "Dr. Test - SCOPE".into(),
        credits: "1.0".into(),
    };
    let merged = Timetable::from(TimetableData {
        slots: vec![
            mk_slot("TUE", "A1", "08:00", "08:50", raw::ClassKind::Theory),
            mk_slot("MON", "L2", "14:50", "15:40", raw::ClassKind::Lab),
            mk_slot("MON", "L1", "14:00", "14:50", raw::ClassKind::Lab),
        ],
        courses: vec![],
        semester_id: "AP2026".into(),
        update_time: 1,
    })
    .slots;
    assert_eq!(merged.len(), 2);
    assert_eq!(
        (
            merged[0].day,
            merged[0].start,
            merged[0].end,
            merged[0].slot.as_str()
        ),
        (0, 840, 940, "L1+L2")
    );
    assert_eq!((merged[1].day, merged[1].credits), (1, Some(1.0)));

    // An already-cached ETH slot whose credits were overwritten by an Embedded Project row heals
    // from `courses` on load without requiring a fresh VTOP fetch.
    let healed = Timetable::from(TimetableData {
        slots: vec![raw::TimetableSlot {
            serial: "1".into(),
            day: "TUE".into(),
            slot: "D1".into(),
            course_code: "CSE4006".into(),
            course_type: "ETH".into(),
            room_no: "526".into(),
            block: "CB ALL".into(),
            start_time: "12:00".into(),
            end_time: "12:50".into(),
            name: "Deep Learning".into(),
            kind: raw::ClassKind::Theory,
            faculty: "Bileesh P Babu - SCOPE".into(),
            credits: "1.0".into(),
        }],
        courses: vec![
            raw::TimetableCourse {
                course_code: "CSE4006".into(),
                name: "Deep Learning".into(),
                course_type: "Embedded Theory".into(),
                credits: "3.0".into(),
            },
            raw::TimetableCourse {
                course_code: "CSE4006".into(),
                name: "Deep Learning".into(),
                course_type: "Embedded Project".into(),
                credits: "1.0".into(),
            },
        ],
        semester_id: "AP2026".into(),
        update_time: 1,
    });
    assert_eq!(healed.slots[0].credits, Some(3.0));
}

#[test]
fn projection_counted_lab_sessions_labels_and_validation() {
    // Uses `counted` (not `total`) and halves lab periods into 2-period sessions.
    let counted = project_attendance(synthetic_course(3, 6, 4, ClassKind::Theory), 0, 0, 0);
    assert_eq!(
        (
            counted.percent,
            counted.safe,
            counted.attended,
            counted.total
        ),
        (75.0, true, 3, 4)
    );

    let lab = synthetic_course(6, 8, 8, ClassKind::Lab);
    let base = project_attendance(lab.clone(), 0, 0, 0);
    assert_eq!(
        (base.percent, base.safe, base.attended, base.total),
        (75.0, true, 3, 4)
    );
    let plus_one = project_attendance(lab.clone(), 1, 0, 0);
    assert_eq!(
        (plus_one.percent, plus_one.attended, plus_one.total),
        (80.0, 4, 5)
    );
    let minus_one = project_attendance(lab, 0, 1, 0);
    assert_eq!(
        (
            minus_one.percent,
            minus_one.safe,
            minus_one.attended,
            minus_one.total
        ),
        (60.0, false, 3, 5)
    );

    // Labels truncate to one decimal and never round 74.96% up to 75%.
    let label = |att, tot| {
        project_attendance(synthetic_course(att, tot, tot, ClassKind::Theory), 0, 0, 0).base_label
    };
    assert_eq!(
        (
            label(0, 0).as_str(),
            label(3, 4).as_str(),
            label(1874, 2500).as_str(),
            label(2, 3).as_str(),
            label(7, 10).as_str()
        ),
        ("0", "75", "74.9", "66.6", "70")
    );
    let skip = project_attendance(synthetic_course(3, 4, 4, ClassKind::Theory), 0, 1, 0);
    assert_eq!(
        (skip.label.as_str(), skip.delta_label.as_deref()),
        ("60", Some("−15"))
    );
    assert_eq!(
        project_attendance(synthetic_course(3, 4, 4, ClassKind::Theory), 0, 0, 0).delta_label,
        None
    );

    // Calendar date validation and non-finite credit/percent guards.
    assert_eq!(
        (
            history_day("31-02-2026"),
            history_day("29-02-2025"),
            history_day("29-Feb-2025"),
            history_day("29-02-2024"),
            history_day("29-Feb-2024"),
            history_day("31-04-2026")
        ),
        (None, None, None, Some(19_782), Some(19_782), None)
    );
    assert_eq!(
        (
            credits("NaN"),
            credits("inf"),
            credits("-inf"),
            credits("3.5")
        ),
        (None, None, None, Some(3.5))
    );

    let nan_course = &courses(vec![record("ETH", "3", "4", "NaN%")])[0];
    assert_eq!(
        (
            nan_course.reported_percent,
            nan_course.percent,
            nan_course.safe
        ),
        (None, 75.0, true)
    );
}

mod proptests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn standing_matches_brute_force_and_project_attendance_75_parity(
            attended in 0i32..=200,
            total in 0i32..=200,
            lab in any::<bool>(),
        ) {
            let s = standing(attended, total, None, lab);
            let expected_safe = total == 0 || 4 * i64::from(attended) >= 3 * i64::from(total);
            prop_assert_eq!(s.safe, expected_safe);

            // Parity with project_attendance at zero delta.
            let proj = project_attendance(
                synthetic_course(attended, total, total, ClassKind::Theory),
                0,
                0,
                0,
            );
            prop_assert_eq!(s.safe, proj.safe);

            if total == 0 {
                prop_assert_eq!((s.can_skip, s.must_attend), (0, 0));
            } else if expected_safe {
                // Brute-force oracle: largest k >= 0 with 4*attended >= 3*(total + k).
                let oracle_skip = (0..=400)
                    .take_while(|&k| 4 * i64::from(attended) >= 3 * i64::from(total + k))
                    .last()
                    .unwrap_or(0);
                prop_assert_eq!(s.can_skip, oracle_skip);
                prop_assert_eq!(s.must_attend, 0);
            } else {
                // Brute-force oracle: smallest m >= 1 with 4*(attended + m) >= 3*(total + m).
                let oracle_attend = (1..=800)
                    .find(|&m| 4 * i64::from(attended + m) >= 3 * i64::from(total + m))
                    .unwrap();
                prop_assert_eq!(s.must_attend, oracle_attend);
                prop_assert_eq!(s.can_skip, 0);
            }
        }

        #[test]
        fn standing_handles_extreme_negative_and_non_finite_reported(
            attended in any::<i32>(),
            total in any::<i32>(),
            reported in prop::option::of(prop_oneof![
                Just(f64::NAN),
                Just(f64::INFINITY),
                Just(f64::NEG_INFINITY),
                -100.0f64..200.0,
            ]),
            lab in any::<bool>(),
        ) {
            let s = standing(attended, total, reported, lab);
            prop_assert!(s.can_skip >= 0);
            prop_assert!(s.must_attend >= 0);
            if s.safe {
                prop_assert_eq!(s.must_attend, 0);
            } else {
                prop_assert_eq!(s.can_skip, 0);
                prop_assert!(s.must_attend >= 1);
            }
            if let Some(p) = reported.filter(|p| !p.is_finite()) {
                let fallback = standing(attended, total, None, lab);
                prop_assert_eq!(standing(attended, total, Some(p), lab), fallback);
            }
        }
    }
}
