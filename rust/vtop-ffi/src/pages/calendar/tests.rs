use super::*;

pub(crate) fn entry(date: &str, kind: &str, note: &str) -> CalendarEntry {
    CalendarEntry {
        date: date.into(),
        kind: kind.into(),
        group: "General (Semester)".into(),
        note: note.into(),
    }
}

fn day(date: &str) -> i32 {
    epoch_day(date).unwrap()
}

#[test]
fn entries_classify_like_the_flutter_app() {
    let of = |date, kind, note| {
        let raw = entry(date, kind, note);
        let entry = Entry::of(&raw, day(date));
        (entry.kind, entry.mark, entry.title)
    };
    // 2026-11-05 is a Thursday.
    assert_eq!(
        of("2026-11-05", "Instructional Day", "WorkingDay"),
        (
            CalendarKind::Instructional,
            CalendarMark::Classes,
            "Instructional Day".into()
        )
    );
    assert_eq!(
        of("2026-11-05", "Instructional Day", "LAB FAT"),
        (CalendarKind::LabFat, CalendarMark::LabFat, "Lab FAT".into())
    );
    assert_eq!(
        of("2026-07-14", "Instructional Day", "First Instructional Day").1,
        CalendarMark::Special
    );
    assert_eq!(
        of("2026-11-07", "Holiday", "Deepavali"),
        (
            CalendarKind::Holiday,
            CalendarMark::Holiday,
            "Deepavali".into()
        )
    );
    assert_eq!(
        of("2026-11-02", "No Instructional Day", "No Instructional Day").2,
        "No instructional day"
    );
    assert_eq!(
        of("2026-09-26", "No Instructional Day", "Convocation Day").2,
        "Convocation Day"
    );
    assert_eq!(
        of("2026-09-28", "CAT - II", "Exam Days").0,
        CalendarKind::Exam {
            name: "CAT-II".into()
        }
    );
    assert_eq!(
        of("2026-11-16", "Final Assessment Test", "Exam Days").2,
        "FAT"
    );
    assert_eq!(of("2026-11-14", "Sports Meet", "").0, CalendarKind::Other);
    // A Saturday on Monday's timetable; a Sunday with classes.
    assert_eq!(
        of("2026-11-14", "Instructional Day", "Monday Day Order").0,
        CalendarKind::WorkingDay { follows: Some(0) }
    );
    assert_eq!(
        of("2026-11-15", "Instructional Day", "WorkingDay"),
        (
            CalendarKind::WorkingDay { follows: None },
            CalendarMark::Special,
            "Working day".into()
        )
    );
    // Naming the day's own weekday changes nothing.
    assert_eq!(
        of("2026-11-05", "Instructional Day", "Thursday"),
        (
            CalendarKind::Instructional,
            CalendarMark::Special,
            "Thursday".into()
        )
    );
}

#[test]
fn exam_names() {
    assert_eq!(exam_name("CAT - I"), "CAT-I");
    assert_eq!(exam_name("CAT2"), "CAT-II");
    assert_eq!(exam_name("cat-iii"), "CAT-III");
    assert_eq!(exam_name("Final Assessment Test"), "FAT");
    assert_eq!(exam_name("Mid - Term"), "Mid-Term");
    assert_eq!(day_order("working day - tue timetable"), Some(1));
    assert_eq!(day_order("saturday"), Some(5));
    assert_eq!(day_order("workingday"), None);
}

/// A week of the real Fall 2026-27 calendar around the Lab FAT and
/// Deepavali, then the FAT.
pub(crate) fn fall_2026() -> AcademicCalendarData {
    let entries = [
        ("2026-10-30", "Instructional Day", "WorkingDay"),
        ("2026-10-31", "Instructional Day", "LAB FAT"),
        ("2026-11-01", "Holiday", "Holiday"),
        ("2026-11-02", "No Instructional Day", "No Instructional Day"),
        ("2026-11-03", "Instructional Day", "LAB FAT"),
        ("2026-11-04", "Instructional Day", "LAB FAT"),
        ("2026-11-05", "Instructional Day", "LAB FAT"),
        ("2026-11-06", "Instructional Day", "LAB FAT"),
        ("2026-11-07", "Holiday", "Deepavali"),
        ("2026-11-08", "Holiday", "Deepavali"),
        ("2026-11-09", "Holiday", "Deepavali"),
        ("2026-11-10", "Holiday", "Deepavali"),
        ("2026-11-11", "Instructional Day", "WorkingDay"),
        ("2026-11-12", "Instructional Day", "WorkingDay"),
        ("2026-11-13", "Instructional Day", "WorkingDay"),
        (
            "2026-11-14",
            "Instructional Day",
            "Engineering Clinics Expo*",
        ),
        ("2026-11-15", "Holiday", "Holiday"),
        ("2026-11-16", "Final Assessment Test", "Exam Days"),
        ("2026-11-17", "Final Assessment Test", "Exam Days"),
        ("2026-11-21", "Final Assessment Test", "Exam Days"),
        ("2026-11-22", "Holiday", "Holiday"),
        ("2026-11-23", "Final Assessment Test", "Exam Days"),
        ("2026-12-01", "Final Assessment Test", "Exam Days"),
    ];
    let mut entries: Vec<CalendarEntry> = entries
        .iter()
        .map(|(date, kind, note)| entry(date, kind, note))
        .collect();
    // Another class group's day is ignored when General ones exist.
    entries.push(CalendarEntry {
        group: "Freshers".into(),
        ..entry("2026-11-12", "Holiday", "Freshers Day")
    });
    AcademicCalendarData {
        entries,
        semester_id: "AP2026272".into(),
        update_time: 9,
    }
}

#[test]
fn no_classes_before_the_first_listed_day() {
    // Classes start Wednesday 2026-12-02; Tuesday 2026-12-01 is not listed.
    let data = AcademicCalendarData {
        entries: vec![
            entry("2026-12-02", "Instructional Day", "First Instructional Day"),
            entry("2026-12-03", "Instructional Day", "WorkingDay"),
        ],
        semester_id: "AP2026273".into(),
        update_time: 0,
    };
    let calendar = SemesterCalendar::of(&data);
    let state = |date| calendar.class_day(day(date), false, &[]);
    for (date, want) in [
        ("2026-11-30", ClassDay::Off),
        ("2026-12-01", ClassDay::Off),
        ("2026-12-02", ClassDay::Held),
        ("2026-12-03", ClassDay::Held),
        // After the last listed day, later months may not be listed yet.
        ("2026-12-04", ClassDay::Held),
    ] {
        assert_eq!(state(date), want, "{date}");
    }
    assert_eq!(calendar.first_class_day(), Some(day("2026-12-02")));
    // The agenda's header has room only for a short name.
    assert_eq!(
        calendar.mark_on(day("2026-12-02")),
        Some((CalendarMark::Special, "First day".into()))
    );
}

#[test]
fn months_days_and_events() {
    let data = fall_2026();
    let calendar = SemesterCalendar::of(&data);
    let today = day("2026-11-05");
    let view = calendar.view(&data, today);
    assert_eq!(
        view.months
            .iter()
            .map(|m| m.month.as_str())
            .collect::<Vec<_>>(),
        ["2026-10", "2026-11", "2026-12"]
    );
    let november = &view.months[1];
    assert_eq!(november.days.len(), 30);
    assert_eq!(november.days[0].date, "2026-11-01");
    assert_eq!(november.days[17].day, day("2026-11-18"));
    assert_eq!(november.days[17].kind, None);
    assert_eq!(november.days[11].mark, Some(CalendarMark::Classes));
    assert_eq!(november.days[6].label, "Holiday (Deepavali)");
    // Fri 6 (Lab FAT), Wed 11, Thu 12, Fri 13 and Sat 14.
    assert_eq!(view.days_left, 5);
    assert_eq!(
        view.next_holiday.map(|day| day.title),
        Some("Deepavali".to_string())
    );
    let rows: Vec<(String, String, String)> = november
        .events
        .iter()
        .map(|e| (e.first_date.clone(), e.last_date.clone(), e.title.clone()))
        .collect();
    let row = |a: &str, b: &str, t: &str| (a.to_string(), b.to_string(), t.to_string());
    assert_eq!(
        rows,
        [
            // From October, whole; the weekly Sunday and Monday off are
            // not rows of their own.
            row("2026-10-31", "2026-11-06", "Lab FAT"),
            row("2026-11-07", "2026-11-10", "Deepavali"),
            row("2026-11-14", "2026-11-14", "Engineering Clinics Expo*"),
            // Holidays inside the exam weeks don't split it.
            row("2026-11-16", "2026-12-01", "FAT"),
        ]
    );
    assert_eq!(november.events[1].mark, CalendarMark::Holiday);
    assert_eq!(view.months[2].events.len(), 1);
}

#[test]
fn mixed_days_off_are_one_row_with_parts() {
    let data = AcademicCalendarData {
        entries: vec![
            entry("2026-10-17", "Instructional Day", "WorkingDay"),
            entry("2026-10-18", "Holiday", "Holiday"),
            entry("2026-10-19", "No Instructional Day", "No Instructional Day"),
            entry("2026-10-20", "Holiday", "Vijaya Dashami / Dussehra"),
            entry("2026-10-21", "Instructional Day", "WorkingDay"),
        ],
        semester_id: "S".into(),
        update_time: 1,
    };
    let calendar = SemesterCalendar::of(&data);
    let events = calendar.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].title, "3 days off");
    assert_eq!(events[0].mark, CalendarMark::Holiday);
    assert_eq!(
        events[0]
            .parts
            .iter()
            .map(|p| p.title.as_str())
            .collect::<Vec<_>>(),
        [
            "Holiday",
            "No instructional day",
            "Vijaya Dashami / Dussehra"
        ]
    );
}
