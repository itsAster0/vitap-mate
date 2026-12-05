use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use vtop_analytics::records;

use super::*;
use crate::ATTENDANCE_DETAIL;

/// Monday 2025-07-07, the default calendar's first class day.
fn d0() -> i32 {
    records::epoch_day("2025-07-07").unwrap()
}

fn iso(day: i32) -> String {
    vtop_client::dates::iso_date(i64::from(day))
}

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

fn course(code: &str, kind: &str, attended: i32, total: i32) -> Value {
    json!({
        "serial": "1", "category": "", "course_name": format!("{code} - {code} name - Embedded"),
        "course_code": "", "course_type": kind, "faculty_detail": "",
        "classes_attended": attended.to_string(), "total_classes": total.to_string(),
        "attendance_percentage": "", "attendence_fat_cat": "-", "debar_status": "-",
        "course_id": format!("AM_{code}"),
    })
}

struct Fixture {
    core: Core,
    dir: PathBuf,
}

impl Fixture {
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
            &json!({"semesters": [
                {"id": "AP2", "name": "Fall Semester 2025-26"},
                {"id": "AP1", "name": "Winter Semester 2024-25"}
            ], "update_time": 1}),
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
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn cached_wrapped_requires_finished_calendar_with_class_days() {
    let fixture = Fixture::new("calendar-gate");
    let today = fixture.core.ist_now().0;

    // Classes still running or ended yesterday: none.
    fixture.page(CALENDAR, &calendar(today - 5..=today + 1, &[]));
    assert_eq!(fixture.core.cached_wrapped("f".into()), None);
    fixture.page(CALENDAR, &calendar(today - 5..today, &[]));
    assert_eq!(fixture.core.cached_wrapped("f".into()), None);

    // No instructional days or missing calendar file: none, and missing days is empty.
    fixture.page(CALENDAR, &calendar([], &[(d0(), "Holiday")]));
    assert_eq!(fixture.core.cached_wrapped("f".into()), None);
    assert!(fixture.core.wrapped_missing_days("f".into()).is_empty());
    let _ = fs::remove_file(fixture.dir.join(format!("{PAGES}/AP2/{CALENDAR}")));
    assert_eq!(fixture.core.cached_wrapped("f".into()), None);

    // Classes finished at least two days ago: returns report.
    fixture.page(
        CALENDAR,
        &calendar(today - 5..today - 1, &[(today + 3, "CAT - I")]),
    );
    let report = fixture.core.cached_wrapped("f".into()).expect("report");
    assert_eq!(
        (report.first_day, report.last_day, report.window_end),
        (today - 5, today - 2, today + 3)
    );
}

#[test]
fn cached_wrapped_assembles_all_on_disk_pages() {
    let fixture = Fixture::new("assemble");
    let d = d0();

    fixture.page(
        ATTENDANCE,
        &json!({"records": [course("CSE1001", "ETH", 45, 50)], "semester_id": "AP2", "update_time": 1}),
    );
    fixture.core.write(
        &format!("{PAGES}/AP1/{ATTENDANCE}"),
        &json!({"records": [course("MAT1001", "ETH", 40, 50)], "semester_id": "AP1", "update_time": 1}),
    );
    let history_records: Vec<Value> = (0..5)
        .map(|i| json!({"serial": "1", "date": dmy(d + i), "slot": "A1", "day_time": "MON / 08:00-08:50", "status": "Present", "remark": ""}))
        .collect();
    fixture.page(
        &format!("{ATTENDANCE_DETAIL}/CSE1001.theory.json"),
        &json!({"records": history_records, "semester_id": "AP2", "update_time": 1, "course_id": "", "course_type": ""}),
    );
    fixture.page(
        TIMETABLE,
        &json!({"slots": [{"serial": "1", "day": "MON", "slot": "A1", "course_code": "CSE1001", "course_type": "",
            "room_no": "101", "block": "AB1", "start_time": "08:00", "end_time": "08:50", "name": "CSE1001",
            "kind": "Theory", "faculty": "FAC ONE - SCOPE", "credits": "3"}], "courses": [], "semester_id": "AP2", "update_time": 1}),
    );
    fixture.page(
        "marks.json",
        &json!({"records": [{"serial": "1", "coursecode": "CSE1001", "coursetitle": "CSE1001 name",
            "coursetype": "Embedded Theory", "faculity": "", "slot": "A1",
            "marks": [{"serial": "1", "markstitle": "QUIZ1", "maxmarks": "50", "weightage": "20",
                "status": "Present", "scoredmark": "50", "weightagemark": "", "remark": ""}]}],
            "semester_id": "AP2", "update_time": 1}),
    );
    fixture.page(
        "exam_schedule.json",
        &json!({"exams": [{"exam_type": "CAT1", "records": [{"serial": "1", "slot": "A1",
            "course_name": "CSE1001", "course_code": "CSE1001", "course_type": "ETH", "course_id": "",
            "exam_date": "01-Aug-2025", "exam_session": "FN", "reporting_time": "",
            "exam_time": "09:30 AM - 11:00 AM", "venue": "AB1-101", "seat_location": "", "seat_no": ""}]}],
            "semester_id": "AP2", "update_time": 1}),
    );
    fixture.page(
        "grades.json",
        &json!({"courses": [{"serial": "1", "course_code": "CSE1001", "course_title": "CSE1001",
            "course_type": "Theory Only", "grading_type": "RG", "grand_total": "95", "grade": "S",
            "course_id": "AP2_CSE1001"}], "semesters": [], "semester_id": "AP2", "update_time": 1}),
    );
    fixture.shared(
        "grade_history.json",
        &json!({"student": {"reg_no": "22BCE0001", "name": "", "programme_branch": "", "programme_mode": "",
            "study_system": "", "gender": "", "year_joined": "", "edu_status": "", "school": "", "campus": ""},
            "records": [
                {"serial": "1", "course_code": "MAT1001", "course_title": "MAT1001", "course_type": "TH",
                    "credits": "4", "grade": "A", "exam_month": "Apr-2025", "result_declared": "",
                    "course_distribution": "PC", "attempts": []},
                {"serial": "2", "course_code": "CSE1001", "course_title": "CSE1001", "course_type": "TH",
                    "credits": "4", "grade": "S", "exam_month": "Nov-2025", "result_declared": "",
                    "course_distribution": "PC", "attempts": []}
            ],
            "cgpa": {"credits_registered": "8", "credits_earned": "8", "cgpa": "9.5",
                "s_grades": "1", "a_grades": "1", "b_grades": "0", "c_grades": "0", "d_grades": "0",
                "e_grades": "0", "f_grades": "0", "n_grades": "0"}, "update_time": 1}),
    );
    fixture.shared(
        "outing_general.json",
        &json!({"student": null, "notice": "", "records": [{"serial": "1", "place": "Home",
            "purpose": "home", "from_date": iso(d + 10), "from_time": "09:00 AM", "to_date": iso(d + 12),
            "to_time": "06:00 PM", "status": "Accepted", "pass_id": "", "cancel_id": ""}],
            "out_hours": [], "in_hours": [], "place_max_length": 0, "purpose_max_length": 0,
            "max_days_ahead": 0, "max_days_away": 0, "update_time": 1}),
    );
    fixture.shared(
        "outing_weekend.json",
        &json!({"student": null, "notice": "", "records": [{"serial": "1", "hostel_block": "",
            "room_number": "", "place": "Guntur", "purpose": "", "time_slot": "",
            "date": iso(d + 20), "status": "Accepted", "pass_id": "", "cancel_id": ""}],
            "places": [], "time_slots": [], "purpose_max_length": 0, "max_days_ahead": 0,
            "weekdays": [], "update_time": 1}),
    );
    fixture.shared(
        &format!("biometric/{d}.json"),
        &json!({"records": [{"serial": "1", "punch_date": "", "punch_time": "07:12:00",
            "venue": "MH2-FACE-OUT-1"}], "requested_date": "", "update_time": i64::from(d + 1) * 86_400}),
    );

    let report = fixture.core.cached_wrapped("f".into()).expect("report");
    assert_eq!(
        (report.semester_id.as_str(), report.semester_name.as_str()),
        ("AP2", "Fall Semester 2025-26")
    );
    assert!(report.attendance.is_some());
    assert!(report.streak.is_some());
    assert!(report.places.is_some());
    assert!(report.full_marks.is_some());
    assert!(report.exams.is_some());
    assert!(report.grades.is_some());
    assert!(report.cgpa.is_some());
    assert!(report.previous.is_some());
    assert!(report.outings.is_some());
    assert!(report.campus.is_some());
}

#[test]
fn wrapped_missing_days_reads_complete_biometric_cache() {
    let fixture = Fixture::new("missing-days");
    let d = d0();
    fixture.page(CALENDAR, &calendar(d..d + 3, &[]));
    // Complete (fetched next day) vs incomplete (fetched at noon on that day).
    fixture.shared(
        &format!("biometric/{d}.json"),
        &json!({"records": [{"serial": "1", "punch_date": "", "punch_time": "07:12:00",
            "venue": "MH2-FACE-OUT-1"}], "requested_date": "", "update_time": i64::from(d + 1) * 86_400}),
    );
    fixture.shared(
        &format!("biometric/{}.json", d + 1),
        &json!({"records": [{"serial": "1", "punch_date": "", "punch_time": "08:30:00",
            "venue": "MH2-FACE-IN-1"}], "requested_date": "",
            "update_time": i64::from(d + 1) * 86_400 - 19_800 + 12 * 3600}),
    );
    assert_eq!(
        fixture.core.wrapped_missing_days("f".into()),
        [d + 1, d + 2]
    );
}

#[test]
fn wrapped_stale_reflects_cached_grades_and_history() {
    let fixture = Fixture::new("stale");
    // Nothing cached yet: both grades and history need fetching.
    let stale = fixture.core.wrapped_stale("f".into(), "AP2".into());
    assert!(stale.grades && stale.grade_history);

    // Once grades and grade history are cached and populate the story, neither is stale.
    let now = fixture.core.shared.runtime.clock().now_ms() / 1000;
    fixture.page(
        "grades.json",
        &json!({"courses": [{"serial": "1", "course_code": "CSE1001", "course_title": "CSE1001",
            "course_type": "Theory Only", "grading_type": "RG", "grand_total": "95", "grade": "S",
            "course_id": "AP2_CSE1001"}], "semesters": [], "semester_id": "AP2", "update_time": now}),
    );
    fixture.shared(
        "grade_history.json",
        &json!({"student": {"reg_no": "", "name": "", "programme_branch": "", "programme_mode": "",
            "study_system": "", "gender": "", "year_joined": "", "edu_status": "", "school": "", "campus": ""},
            "records": [{"serial": "1", "course_code": "CSE1001", "course_title": "CSE1001", "course_type": "TH",
                "credits": "4", "grade": "S", "exam_month": "Nov-2025", "result_declared": "",
                "course_distribution": "PC", "attempts": []}],
            "cgpa": {"credits_registered": "4", "credits_earned": "4", "cgpa": "10",
                "s_grades": "1", "a_grades": "0", "b_grades": "0", "c_grades": "0", "d_grades": "0",
                "e_grades": "0", "f_grades": "0", "n_grades": "0"}, "update_time": now}),
    );
    let fresh = fixture.core.wrapped_stale("f".into(), "AP2".into());
    assert!(!fresh.grades && !fresh.grade_history);
}
