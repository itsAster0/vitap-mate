use vtop_core::types::PerExamScheduleRecord;

use super::*;

fn record(code: &str, kind: &str, date: &str, time: &str) -> ExamScheduleRecord {
    ExamScheduleRecord {
        serial: "1".into(),
        slot: "A1+TA1".into(),
        course_name: format!("{code} name"),
        course_code: code.into(),
        course_type: kind.into(),
        course_id: "AP1".into(),
        exam_date: date.into(),
        exam_session: "FN".into(),
        reporting_time: "09:15 AM".into(),
        exam_time: time.into(),
        venue: "AB1-101".into(),
        seat_location: "R6C6".into(),
        seat_no: "14".into(),
    }
}

fn data(groups: Vec<(&str, Vec<ExamScheduleRecord>)>) -> ExamScheduleData {
    ExamScheduleData {
        exams: groups
            .into_iter()
            .map(|(exam_type, records)| PerExamScheduleRecord {
                exam_type: exam_type.into(),
                records,
            })
            .collect(),
        semester_id: "AP1".into(),
        update_time: 1_000,
    }
}

fn day(date: &str) -> i32 {
    records::epoch_day(date).unwrap()
}

#[test]
fn papers_are_dated_timed_and_sorted() {
    let exams = Exams::new(
        data(vec![
            ("FAT", vec![record("CSE2001", "ETH", "-", "-")]),
            (
                "CAT2",
                vec![
                    record("MAT1001", "TH", "11-Aug-2026", "02:00 PM - 03:30 PM"),
                    record("CSE2001", "ETH", "10-Aug-2026", "09:30 AM - 11:00 AM"),
                    record("CSE2001", "ELA", "-", "-"),
                ],
            ),
            ("CAT1", vec![record("X", "TH", "01-Jul-2026", "")]),
            ("Mid", vec![]),
        ]),
        (day("2026-08-01"), 0),
    );
    let names: Vec<_> = exams.groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["CAT-I", "CAT-II", "FAT"]);
    let cat2 = &exams.groups[1].papers;
    let keys: Vec<_> = cat2.iter().map(|p| p.key.as_str()).collect();
    assert_eq!(keys, ["CSE2001.theory", "MAT1001.theory", "CSE2001.lab"]);
    let first = &cat2[0];
    assert_eq!(first.day, Some(day("2026-08-10")));
    assert_eq!(
        (first.start, first.end, first.reporting),
        (Some(570), Some(660), Some(555))
    );
    assert_eq!(
        (first.seat.as_deref(), first.session.as_deref()),
        (Some("R6 · C6"), Some("FN"))
    );
    assert_eq!(cat2[2].kind, ClassKind::Lab);
    let undated = &exams.groups[2].papers[0];
    assert_eq!(
        (undated.day, undated.start, undated.venue.as_deref()),
        (None, None, Some("AB1-101"))
    );
    // CAT-I is over; CAT-II is still to come.
    assert_eq!(exams.opens, 1);
}

#[test]
fn opens_on_the_next_exam_else_the_last_dated() {
    let schedule = || {
        data(vec![
            (
                "CAT1",
                vec![record("A", "TH", "10-Aug-2026", "09:30 AM - 11:00 AM")],
            ),
            ("CAT2", vec![record("A", "TH", "10-Sep-2026", "")]),
        ])
    };
    // Today, before the paper starts.
    assert_eq!(Exams::new(schedule(), (day("2026-08-10"), 9 * 60)).opens, 0);
    assert_eq!(
        Exams::new(schedule(), (day("2026-08-10"), 12 * 60)).opens,
        1
    );
    // Untimed papers last the day.
    assert_eq!(
        Exams::new(schedule(), (day("2026-09-10"), 20 * 60)).opens,
        1
    );
    assert_eq!(Exams::new(schedule(), (day("2026-09-11"), 0)).opens, 1);
    assert_eq!(Exams::new(data(vec![]), (0, 0)).opens, 0);
}

#[test]
fn a_paper_is_done_once_its_start_passes_in_india() {
    let paper = |date: &str, time: &str| ScheduledPaper::from(&record("A", "TH", date, time));
    let timed = paper("10-Aug-2026", "09:30 AM - 11:00 AM");
    let untimed = paper("10-Aug-2026", "");
    let undated = paper("-", "-");
    // Unix ms at `minute` on 2026-08-10 in India (UTC+05:30).
    let at = |days: i32, minute: i64| {
        (i64::from(day("2026-08-10") + days) * 86_400 + minute * 60 - 19_800) * 1000
    };
    for (paper, at_ms, done) in [
        (&timed, at(-1, 23 * 60), false),
        (&timed, at(0, 9 * 60 + 29), false),
        (&timed, at(0, 9 * 60 + 30), true),
        (&timed, at(1, 0), true),
        (&untimed, at(0, 23 * 60 + 58), false),
        (&untimed, at(0, 23 * 60 + 59), true),
        // 00:10 the next day in India is still the 10th in UTC.
        (&untimed, at(1, 10), true),
        (&undated, at(400, 0), false),
    ] {
        assert_eq!(
            exam_paper_done(paper.clone(), at_ms),
            done,
            "{:?} {:?} at {at_ms}",
            paper.day,
            paper.start
        );
    }
}

/// Fall 2024-25 (freshers'): one CAT, which VTOP lists after the FAT.
#[test]
fn exams_in_date_order() {
    let exams = Exams::new(
        data(vec![
            (
                "FAT",
                vec![
                    record("ECE1005", "ETH", "06-Jan-2025", "10:00 AM - 01:00 PM"),
                    record("CHY1008", "ETH", "03-Jan-2025", "10:00 AM - 01:00 PM"),
                ],
            ),
            (
                "CAT",
                vec![
                    record("ENG1006", "ETH", "15-Nov-2024", "02:00 PM - 03:30 PM"),
                    record("STS0101", "TH", "15-Nov-2024", "10:00 AM - 11:00 AM"),
                    record("CHY1008", "ETH", "11-Nov-2024", "10:00 AM - 11:30 AM"),
                ],
            ),
        ]),
        (day("2026-11-17"), 0),
    );
    let names: Vec<_> = exams.groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["CAT", "FAT"]);
    let cat: Vec<_> = exams.groups[0]
        .papers
        .iter()
        .map(|p| p.code.as_str())
        .collect();
    assert_eq!(cat, ["CHY1008", "STS0101", "ENG1006"]);
    assert_eq!(exams.groups[1].papers[0].code, "CHY1008");
    // All over: opens on the last, the FAT.
    assert_eq!(exams.opens, 1);

    // Dated exams by date, whatever their names; undated ones last, CATs first.
    let exams = Exams::new(
        data(vec![
            ("FAT", vec![record("A", "TH", "-", "-")]),
            ("CAT2", vec![record("A", "TH", "-", "-")]),
            (
                "CAT1",
                vec![record("A", "TH", "10-Aug-2026", "02:00 PM - 03:30 PM")],
            ),
            (
                "Mid-Term",
                vec![record("A", "TH", "10-Aug-2026", "09:30 AM - 11:00 AM")],
            ),
        ]),
        (0, 0),
    );
    let names: Vec<_> = exams.groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["Mid-Term", "CAT-I", "CAT-II", "FAT"]);
}

#[test]
fn seats_and_dashes() {
    assert_eq!(seat("r12c3"), "R12 · C3");
    assert_eq!(seat("Row 2"), "Row 2");
    assert_eq!(seat("RC"), "RC");
    assert_eq!(value(" - "), None);
    assert_eq!(value("  "), None);
    assert_eq!(value(" AB1-101 ").as_deref(), Some("AB1-101"));
    assert_eq!(rank("CAT-III"), 3);
    assert!(rank("FAT") < rank("Lab"));
    assert!(rank("CAT") < rank("FAT"));
}

#[test]
fn dated_papers_land_on_their_days() {
    let mut days: Vec<TimetableDay> = (day("2026-08-10")..day("2026-08-12"))
        .map(|d| TimetableDay {
            day: d,
            classes: Vec::new(),
            mark: None,
            title: None,
            holds_theory: true,
            last_class_day: false,
            papers: Vec::new(),
            class_days_left: 0,
            upcoming_exam: None,
        })
        .collect();
    fill_papers(
        &mut days,
        Some(data(vec![(
            "CAT1",
            vec![
                record("B", "TH", "10-Aug-2026", "02:00 PM - 03:30 PM"),
                record("A", "TH", "10-Aug-2026", "09:30 AM - 11:00 AM"),
                record("C", "TH", "-", "-"),
                record("D", "TH", "20-Aug-2026", "09:30 AM - 11:00 AM"),
            ],
        )])),
    );
    let first: Vec<_> = days[0]
        .papers
        .iter()
        .map(|p| (p.name.as_str(), p.course.as_str(), p.start))
        .collect();
    assert_eq!(
        first,
        [
            ("CAT-I", "A name", Some(570)),
            ("CAT-I", "B name", Some(840))
        ]
    );
    assert!(days[1].papers.is_empty());
}
