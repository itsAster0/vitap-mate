use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use vmate_domain::pages::grades_plan::GradeCount;
use vmate_domain::pages::records;
use vmate_domain::pages::wrapped::*;

use super::*;
use crate::ATTENDANCE_DETAIL;

/// Monday 2025-07-07, the default calendar's first class day.
fn d0() -> i32 {
    records::epoch_day("2025-07-07").unwrap()
}

fn iso(day: i32) -> String {
    vtop_client::dates::iso_date(i64::from(day))
}

/// "DD-MM-YYYY", as VTOP dates a history.
fn dmy(day: i32) -> String {
    let iso = iso(day);
    format!("{}-{}-{}", &iso[8..10], &iso[5..7], &iso[..4])
}

fn calendar(instructional: impl IntoIterator<Item = i32>, others: &[(i32, &str)]) -> Value {
    let mut entries: Vec<(i32, Value)> = instructional
        .into_iter()
        .map(|day| {
            (
                day,
                json!({"date": iso(day), "kind": "Instructional Day", "group": "General (Semester)", "note": ""}),
            )
        })
        .collect();
    entries.extend(others.iter().map(|&(day, kind)| {
        (
            day,
            json!({"date": iso(day), "kind": kind, "group": "General (Semester)", "note": ""}),
        )
    }));
    entries.sort_by_key(|(day, _)| *day);
    let entries: Vec<Value> = entries.into_iter().map(|(_, entry)| entry).collect();
    json!({"entries": entries, "semester_id": "AP2", "update_time": 1})
}

/// `kind` "ETH" (theory) or "ELA" (lab); no VTOP percentage, so all of `total` counts.
fn course(code: &str, kind: &str, attended: i32, total: i32) -> Value {
    json!({
        "serial": "1", "category": "", "course_name": format!("{code} - {code} name - Embedded"),
        "course_code": "", "course_type": kind, "faculty_detail": "",
        "classes_attended": attended.to_string(), "total_classes": total.to_string(),
        "attendance_percentage": "", "attendence_fat_cat": "-", "debar_status": "-",
        "course_id": format!("AM_{code}"),
    })
}

fn attendance(semester: &str, courses: Vec<Value>) -> Value {
    json!({"records": courses, "semester_id": semester, "update_time": 1})
}

/// Classes as (day, "08:00-08:50", "Present" / "Absent" / "On Duty" / "Not Posted", slot).
fn history(classes: &[(i32, &str, &str, &str)]) -> Value {
    let records: Vec<Value> = classes
        .iter()
        .map(|&(day, time, status, slot)| {
            json!({"serial": "1", "date": dmy(day), "slot": slot, "day_time": format!("MON / {time}"), "status": status, "remark": ""})
        })
        .collect();
    json!({"records": records, "semester_id": "AP2", "update_time": 1, "course_id": "", "course_type": ""})
}

fn general(day: i32, to: i32, status: &str, place: &str) -> Value {
    json!({"serial": "1", "place": place, "purpose": "home", "from_date": iso(day), "from_time": "09:00 AM",
        "to_date": iso(to), "to_time": "06:00 PM", "status": status, "pass_id": "", "cancel_id": ""})
}

fn weekend(day: i32, status: &str, place: &str) -> Value {
    json!({"serial": "1", "hostel_block": "", "room_number": "", "place": place, "purpose": "",
        "time_slot": "", "date": iso(day), "status": status, "pass_id": "", "cancel_id": ""})
}

/// Grades this semester as (code, grade).
fn grades(courses: &[(&str, &str)]) -> Value {
    let courses: Vec<Value> = courses
        .iter()
        .map(|&(code, grade)| {
            json!({"serial": "1", "course_code": code, "course_title": code, "course_type": "Theory Only",
                "grading_type": "RG", "grand_total": "90", "grade": grade, "course_id": format!("AP2_{code}")})
        })
        .collect();
    json!({"courses": courses, "semesters": [], "semester_id": "AP2", "update_time": 1})
}

/// The grade history as (code, credits, grade, exam month).
fn grade_history(courses: &[(&str, &str, &str, &str)], cgpa: &str, earned: &str) -> Value {
    let records: Vec<Value> = courses
        .iter()
        .map(|&(code, credits, grade, month)| {
            json!({"serial": "1", "course_code": code, "course_title": code, "course_type": "TH",
                "credits": credits, "grade": grade, "exam_month": month, "result_declared": "",
                "course_distribution": "PC", "attempts": []})
        })
        .collect();
    let student = json!({"reg_no": "", "name": "", "programme_branch": "", "programme_mode": "",
        "study_system": "", "gender": "", "year_joined": "", "edu_status": "", "school": "", "campus": ""});
    let cgpa = json!({"credits_registered": earned, "credits_earned": earned, "cgpa": cgpa,
        "s_grades": "0", "a_grades": "0", "b_grades": "0", "c_grades": "0", "d_grades": "0",
        "e_grades": "0", "f_grades": "0", "n_grades": "0"});
    json!({"student": student, "records": records, "cgpa": cgpa, "update_time": 1})
}

struct Fixture {
    core: Core,
    dir: PathBuf,
}

impl Fixture {
    /// AP2 (picked) after AP1, with the default calendar: classes on the 60 days from
    /// [`d0`], the FAT ten days after the last.
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("vmate-core-wrapped-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for sub in [
            format!("{PAGES}/AP2/{ATTENDANCE_DETAIL}"),
            format!("{PAGES}/AP1"),
            format!("{PAGES}/biometric"),
        ] {
            fs::create_dir_all(dir.join(sub)).unwrap();
        }
        let core = Core::for_test(&dir);
        core.write(
            SEMESTERS,
            &json!({"semesters": [{"id": "AP2", "name": "Fall Semester 2025-26"},
                {"id": "AP1", "name": "Winter Semester 2024-25"}], "update_time": 1}),
        );
        core.write(crate::SELECTED, &"AP2");
        let fixture = Self { core, dir };
        fixture.page(
            CALENDAR,
            &calendar(d0()..d0() + 60, &[(d0() + 70, "Final Assessment Test")]),
        );
        fixture
    }

    fn page(&self, file: &str, value: &Value) {
        self.core.write(&format!("{PAGES}/AP2/{file}"), value);
    }

    fn shared(&self, file: &str, value: &Value) {
        self.core.write(&format!("{PAGES}/{file}"), value);
    }

    fn history(&self, key: &str, classes: &[(i32, &str, &str, &str)]) {
        self.page(
            &format!("{ATTENDANCE_DETAIL}/{key}.json"),
            &history(classes),
        );
    }

    fn report(&self) -> WrappedReport {
        self.core.cached_wrapped("f".into()).expect("a report")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn none_before_classes_end() {
    let fixture = Fixture::new("before");
    let today = fixture.core.ist_now().0;
    fixture.page(CALENDAR, &calendar(today - 5..=today + 1, &[]));
    assert_eq!(fixture.core.cached_wrapped("f".into()), None);
    // The day after the last class is still too early.
    fixture.page(CALENDAR, &calendar(today - 5..today, &[]));
    assert_eq!(fixture.core.cached_wrapped("f".into()), None);
    fixture.page(
        CALENDAR,
        &calendar(today - 5..today - 1, &[(today + 3, "CAT - I")]),
    );
    let report = fixture.report();
    assert_eq!(
        (report.first_day, report.last_day, report.window_end),
        (today - 5, today - 2, today + 3)
    );
}

#[test]
fn none_without_instructional_days() {
    let fixture = Fixture::new("no-classes");
    fixture.page(CALENDAR, &calendar([], &[(d0(), "Holiday")]));
    assert_eq!(fixture.core.cached_wrapped("f".into()), None);
    assert!(fixture.core.wrapped_missing_days("f".into()).is_empty());
    let _ = fs::remove_file(fixture.dir.join(format!("{PAGES}/AP2/{CALENDAR}")));
    assert_eq!(fixture.core.cached_wrapped("f".into()), None);
}

#[test]
fn opening_facts_come_from_the_calendar_and_attendance() {
    let fixture = Fixture::new("opening");
    fixture.page(
        CALENDAR,
        &calendar(
            d0()..d0() + 5,
            &[(d0() + 6, "Holiday"), (d0() + 8, "Holiday")],
        ),
    );
    fixture.page(
        ATTENDANCE,
        &attendance(
            "AP2",
            vec![
                course("CSE1001", "ETH", 1, 1),
                course("CSE1001", "ELA", 2, 2),
                course("MAT1001", "ETH", 1, 1),
            ],
        ),
    );
    let report = fixture.report();
    assert_eq!(
        (report.semester_id.as_str(), report.semester_name.as_str()),
        ("AP2", "Fall Semester 2025-26")
    );
    // d0 + 6 is a Sunday: only the weekday holiday counts.
    assert_eq!(
        (report.courses, report.class_day_count, report.holidays),
        (2, 5, 1)
    );
    assert_eq!(report.class_days, (d0()..d0() + 5).collect::<Vec<_>>());
}

#[test]
fn streak_runs_across_courses_in_time_order() {
    let fixture = Fixture::new("streak");
    let d = d0();
    fixture.page(
        ATTENDANCE,
        &attendance(
            "AP2",
            vec![
                course("CSE1001", "ETH", 2, 3),
                course("MAT1001", "ETH", 3, 3),
            ],
        ),
    );
    fixture.history(
        "CSE1001.theory",
        &[
            (d, "08:00-08:50", "Present", "A1"),
            (d + 1, "08:00-08:50", "Present", "A1"),
            (d + 1, "09:00-09:50", "Present", "A1"),
            (d + 2, "10:00-10:50", "Absent", "A1"),
        ],
    );
    fixture.history(
        "MAT1001.theory",
        &[
            (d, "10:00-10:50", "Present", "B1"),
            (d + 1, "10:00-10:50", "Not Posted", "B1"),
            (d + 2, "08:00-08:50", "Present", "B1"),
            (d + 3, "08:00-08:50", "On Duty", "B1"),
        ],
    );
    let streak = fixture.report().streak.unwrap();
    assert_eq!(
        (streak.length, streak.first_day, streak.last_day),
        (5, d, d + 2)
    );
}

#[test]
fn first_and_last_slot_days_follow_the_timetable() {
    let fixture = Fixture::new("slots");
    let d = d0();
    fixture.page(
        TIMETABLE,
        &timetable(&[
            (
                "MON", "A1", "CSE1001", "Theory", "08:00", "08:50", "101", "AB1", "X",
            ),
            (
                "MON", "B1", "CSE1001", "Theory", "18:00", "18:50", "101", "AB1", "X",
            ),
        ]),
    );
    fixture.page(
        ATTENDANCE,
        &attendance("AP2", vec![course("CSE1001", "ETH", 3, 4)]),
    );
    fixture.history(
        "CSE1001.theory",
        &[
            (d, "08:00-08:50", "Present", "A1"),
            (d, "18:00-18:50", "Present", "B1"),
            (d + 7, "08:00-08:50", "Absent", "A1"),
            (d + 7, "18:00-18:50", "Present", "B1"),
        ],
    );
    let habits = fixture.report().habits.unwrap();
    assert_eq!((habits.first_slot_days, habits.last_slot_days), (1, 2));
}

/// Slots as (day, slot, code, kind, start, end, room, block, faculty).
#[expect(clippy::type_complexity, reason = "a table of test cases")]
fn timetable(slots: &[(&str, &str, &str, &str, &str, &str, &str, &str, &str)]) -> Value {
    let slots: Vec<Value> = slots
        .iter()
        .map(|&(day, slot, code, kind, start, end, room, block, faculty)| {
            json!({"serial": "1", "day": day, "slot": slot, "course_code": code, "course_type": "",
                "room_no": room, "block": block, "start_time": start, "end_time": end, "name": code,
                "kind": kind, "faculty": faculty, "credits": "3"})
        })
        .collect();
    json!({"slots": slots, "courses": [], "semester_id": "AP2", "update_time": 1})
}

#[test]
fn exams_count_papers_and_the_venue_used_most() {
    let fixture = Fixture::new("exams");
    let paper = |code: &str, venue: &str, time: &str| {
        json!({"serial": "1", "slot": "A1", "course_name": code, "course_code": code, "course_type": "ETH",
            "course_id": "", "exam_date": "01-Aug-2025", "exam_session": "FN", "reporting_time": "",
            "exam_time": time, "venue": venue, "seat_location": "", "seat_no": ""})
    };
    let timed = "09:30 AM - 11:00 AM";
    fixture.page(
        "exam_schedule.json",
        &json!({"exams": [
            {"exam_type": "CAT1", "records": [paper("A", "AB1-101", timed), paper("B", "AB1-102", "")]},
            {"exam_type": "CAT2", "records": [paper("A", "AB1-102", timed)]},
            {"exam_type": "FAT", "records": [paper("A", "-", ""), paper("B", "-", "02:00 PM - 05:30 PM")]},
        ], "semester_id": "AP2", "update_time": 1}),
    );
    let exams = fixture.report().exams.unwrap();
    assert_eq!(
        (exams.cats, exams.fats, exams.top_venue.as_deref()),
        (3, 2, Some("AB1-102"))
    );
    // Timed papers by their times; untimed ones 90 minutes for a CAT, 180 for a FAT.
    assert_eq!(exams.minutes, 90 + 90 + 90 + 180 + 210);
}

#[test]
fn grades_only_when_posted() {
    let fixture = Fixture::new("grades");
    // Not in the history yet either.
    fixture.shared(
        "grade_history.json",
        &grade_history(&[("OLD1001", "4", "A", "Apr-2025")], "9", "4"),
    );
    fixture.page("grades.json", &grades(&[("CSE1001", "-"), ("MAT1001", "")]));
    let report = fixture.report();
    assert_eq!((report.grades, report.cgpa), (None, None));
    fixture.shared(
        "grade_history.json",
        &grade_history(
            &[
                ("CSE1001", "4", "S", "Nov-2025"),
                ("MAT1001", "4", "A", "Nov-2025"),
            ],
            "9.5",
            "8",
        ),
    );
    fixture.page(
        "grades.json",
        &grades(&[("CSE1001", "S"), ("MAT1001", "A")]),
    );
    let grades = fixture.report().grades.unwrap();
    assert_eq!((grades.gpa, grades.s_count), (9.5, 1));
    assert_eq!(
        grades.mix,
        [
            GradeCount {
                grade: "S".into(),
                count: 1
            },
            GradeCount {
                grade: "A".into(),
                count: 1
            }
        ]
    );
}

#[test]
fn outings_window_and_status() {
    let fixture = Fixture::new("outings");
    let (d, end) = (d0(), d0() + 70);
    fixture.shared(
        "outing_general.json",
        &json!({"student": null, "notice": "", "records": [
            general(d - 1, d + 1, "Accepted", "Home"),
            general(d + 10, d + 11, "Waiting for approval", "Home"),
            general(d + 20, d + 22, "Accepted", "Vijayawada"),
        ], "out_hours": [], "in_hours": [], "place_max_length": 0, "purpose_max_length": 0,
            "max_days_ahead": 0, "max_days_away": 0, "update_time": 1}),
    );
    fixture.shared(
        "outing_weekend.json",
        &json!({"student": null, "notice": "", "records": [
            weekend(end, "Accepted", "Guntur"),
            weekend(end + 1, "Accepted", "Guntur"),
            weekend(d + 5, "Rejected", "Guntur"),
        ], "places": [], "time_slots": [], "purpose_max_length": 0, "max_days_ahead": 0,
            "weekdays": [], "update_time": 1}),
    );
    let outings = fixture.report().outings.unwrap();
    assert_eq!((outings.leaves, outings.weekends), (1, 1));
    assert_eq!(outings.longest_leave_days, Some(3));
    assert_eq!(outings.days_away, 3);
}

#[test]
fn previous_semester_change() {
    let fixture = Fixture::new("previous");
    fixture.page(
        ATTENDANCE,
        &attendance("AP2", vec![course("CSE1001", "ETH", 45, 50)]),
    );
    assert_eq!(fixture.report().previous, None);
    fixture.core.write(
        &format!("{PAGES}/AP1/{ATTENDANCE}"),
        &attendance("AP1", vec![course("MAT1001", "ETH", 40, 50)]),
    );
    assert_eq!(
        fixture.report().previous,
        Some(WrappedPrevious {
            semester_name: "Winter Semester 2024-25".into(),
            attendance_change: Some(10),
            gpa_change: None,
        })
    );
    // Lower than last semester: nothing to show.
    fixture.page(
        ATTENDANCE,
        &attendance("AP2", vec![course("CSE1001", "ETH", 35, 50)]),
    );
    assert_eq!(fixture.report().previous, None);
}

#[test]
fn missing_days_skip_complete_cache() {
    let fixture = Fixture::new("missing");
    let d = d0();
    fixture.page(CALENDAR, &calendar(d..d + 3, &[]));
    let biometric = |day: i32, update_time: i64, punches: &[(&str, &str)]| {
        let records: Vec<Value> = punches
            .iter()
            .map(|&(time, venue)| json!({"serial": "1", "punch_date": "", "punch_time": time, "venue": venue}))
            .collect();
        fixture.shared(
            &format!("biometric/{day}.json"),
            &json!({"records": records, "requested_date": "", "update_time": update_time}),
        );
    };
    // Fetched the next day: complete. Fetched at noon that day: not.
    biometric(
        d,
        i64::from(d + 1) * 86_400,
        &[
            ("07:12:00", "MH2-FACE-OUT-1"),
            ("21:48:00", "MH2-FACE-IN-1"),
            ("08:00:00", "AB1-FACE-OUT-1"),
        ],
    );
    biometric(
        d + 1,
        i64::from(d + 1) * 86_400 - 19_800 + 12 * 3600,
        &[("08:30:00", "MH2-FACE-IN-1"), ("16:00:00", "MH2-FACE-IN-1")],
    );
    assert_eq!(
        fixture.core.wrapped_missing_days("f".into()),
        [d + 1, d + 2]
    );
    // The day fetched at noon is still missing, so it isn't cached either.
    let campus = fixture.report().campus.unwrap();
    assert_eq!(
        (campus.days_cached, campus.days_total, campus.days_on_campus),
        (1, 3, 1)
    );
    assert_eq!(
        (
            campus.earliest_entry.as_deref(),
            campus.latest_return.as_deref()
        ),
        (Some("7:12 AM"), Some("9:48 PM"))
    );
}

#[test]
fn previous_gpa_from_the_grade_history() {
    let fixture = Fixture::new("previous-gpa");
    fixture.page(
        ATTENDANCE,
        &attendance("AP2", vec![course("CSE1001", "ETH", 40, 50)]),
    );
    fixture.core.write(
        &format!("{PAGES}/AP1/{ATTENDANCE}"),
        &attendance("AP1", vec![course("MAT1001", "ETH", 45, 50)]),
    );
    let history = |old: &str| {
        grade_history(
            &[
                ("OLD0001", "4", "S", "Nov-2024"),
                ("OLD1001", "4", old, "Apr-2025"),
                ("OLD1002", "4", "A", "Apr-2025"),
                ("CSE1001", "4", "S", "Nov-2025"),
            ],
            "9",
            "16",
        )
    };
    fixture.shared("grade_history.json", &history("B"));
    fixture.page("grades.json", &grades(&[("CSE1001", "S")]));
    // Apr 2025 is 8.5; 10 now. Attendance fell, so only the GPA half.
    assert_eq!(
        fixture.report().previous,
        Some(WrappedPrevious {
            semester_name: "Winter Semester 2024-25".into(),
            attendance_change: None,
            gpa_change: Some(1.5),
        })
    );
    // An old F re-registered now still leaves its session as last semester.
    fixture.shared(
        "grade_history.json",
        &grade_history(
            &[
                ("CSE1001", "4", "F", "Apr-2025"),
                ("OLD1002", "4", "A", "Apr-2025"),
                ("CSE1001", "4", "S", "Nov-2025"),
            ],
            "7",
            "8",
        ),
    );
    assert_eq!(
        fixture.report().previous.and_then(|p| p.gpa_change),
        Some(5.5)
    );
    // Lower now: nothing.
    fixture.shared("grade_history.json", &history("S"));
    fixture.page("grades.json", &grades(&[("CSE1001", "B")]));
    assert_eq!(fixture.report().previous, None);
}

#[test]
fn campus_counts_only_complete_days() {
    let fixture = Fixture::new("campus-complete");
    let d = d0();
    fixture.page(CALENDAR, &calendar(d..d + 2, &[]));
    let biometric = |day: i32, update_time: i64| {
        fixture.shared(
            &format!("biometric/{day}.json"),
            &json!({"records": [{"serial": "1", "punch_date": "", "punch_time": "06:30:00",
                "venue": "MH2-FACE-IN-1"}], "requested_date": "", "update_time": update_time}),
        );
    };
    biometric(d, i64::from(d + 1) * 86_400);
    // Fetched at 06:40 that day: not complete, and still missing.
    biometric(
        d + 1,
        i64::from(d + 1) * 86_400 - 19_800 + 6 * 3600 + 40 * 60,
    );
    assert_eq!(fixture.core.wrapped_missing_days("f".into()), [d + 1]);
    let campus = fixture.report().campus.unwrap();
    assert_eq!(
        (campus.days_cached, campus.days_total, campus.days_on_campus),
        (1, 2, 1)
    );
}

/// A complete cached biometric copy of `day` (fetched the day after) with `punches` entries.
fn punched(fixture: &Fixture, day: i32, punches: usize) {
    let records: Vec<Value> = (0..punches)
        .map(|_| json!({"serial": "1", "punch_date": "", "punch_time": "21:00:00", "venue": "MH2-FACE-IN-1"}))
        .collect();
    fixture.shared(
        &format!("biometric/{day}.json"),
        &json!({"records": records, "requested_date": "", "update_time": i64::from(day + 1) * 86_400}),
    );
}

fn one_leave(fixture: &Fixture, from: i32, to: i32) {
    fixture.shared(
        "outing_general.json",
        &json!({"student": null, "notice": "", "records": [general(from, to, "Accepted", "Home")],
            "out_hours": [], "in_hours": [], "place_max_length": 0, "purpose_max_length": 0,
            "max_days_ahead": 0, "max_days_away": 0, "update_time": 1}),
    );
}

#[test]
fn leave_days_with_a_punch_are_on_campus() {
    let fixture = Fixture::new("leave-biometric");
    let d = d0();
    // A leave for the 10th to the 18th.
    one_leave(&fixture, d + 10, d + 18);
    // No biometric cached: every day of the leave is away, as before.
    let outings = fixture.report().outings.unwrap();
    assert_eq!(
        (outings.days_away, outings.longest_leave_days),
        (9, Some(9))
    );
    assert_eq!(outings.longest_stay_days, 70 - 18);
    // On campus the 11th, 12th, 16th and 17th: the trip home was the 13th to the 15th.
    for day in [11, 12, 16, 17] {
        punched(&fixture, d + day, 1);
    }
    let outings = fixture.report().outings.unwrap();
    assert_eq!(
        (
            outings.leaves,
            outings.days_away,
            outings.longest_leave_days
        ),
        (1, 3, Some(3))
    );
    // From the 16th to the window's end (d + 70).
    assert_eq!(outings.longest_stay_days, 55);
}

/// Marks as (code, [(title, scored of 50)]).
fn marks_page(courses: &[(&str, &[(&str, &str)])]) -> Value {
    let records: Vec<Value> = courses
        .iter()
        .map(|&(code, marks)| {
            let marks: Vec<Value> = marks
                .iter()
                .map(|&(title, scored)| {
                    json!({"serial": "1", "markstitle": title, "maxmarks": "50", "weightage": "20",
                        "status": "Present", "scoredmark": scored, "weightagemark": "", "remark": ""})
                })
                .collect();
            json!({"serial": "1", "coursecode": code, "coursetitle": format!("{code} name"),
                "coursetype": "Embedded Theory", "faculity": "", "slot": "A1", "marks": marks})
        })
        .collect();
    json!({"records": records, "semester_id": "AP2", "update_time": 1})
}

/// Two courses: CSE1001 with 2 of 3 posted at full marks (and a re-evaluation, left out),
/// MAT1001 with 1 of 1 and one not posted.
fn full_marks_fixture(name: &str) -> Fixture {
    let fixture = Fixture::new(name);
    fixture.page(
        "marks.json",
        &marks_page(&[
            (
                "CSE1001",
                &[
                    ("QUIZ1", "50"),
                    ("CAT1", "50"),
                    ("CAT1 Re-evaluation", "50"),
                    ("Assignment", "30"),
                ],
            ),
            ("MAT1001", &[("QUIZ1", "50"), ("CAT2", "")]),
        ]),
    );
    fixture
}

fn kinds(by_kind: &[WrappedKindCount]) -> Vec<(&str, i32)> {
    by_kind.iter().map(|k| (k.kind.as_str(), k.count)).collect()
}
#[test]
fn full_marks_counts_max_scores() {
    let fixture = full_marks_fixture("full-marks");
    let full = fixture.report().full_marks.unwrap();
    assert_eq!((full.count, full.of), (3, 4));
    assert_eq!(kinds(&full.by_kind), [("quizzes", 2), ("CATs", 1)]);
    assert_eq!(
        (full.top_course.as_deref(), full.top_count),
        (Some("CSE1001 name"), 2)
    );
    // None at full marks.
    fixture.page(
        "marks.json",
        &marks_page(&[("CSE1001", &[("QUIZ1", "20")])]),
    );
    assert_eq!(fixture.report().full_marks, None);
}
