use std::cell::RefCell;

use serde_json::{Value, json};
use vtop_proto::spec;
use vtop_proto::types::{
    BiometricData, ExamScheduleData, FullAttendanceData, GradeHistoryData, GradeViewData, MarksData,
};

use super::*;
use crate::records::AttendanceDetail;

const PAGES: &str = "pages";
const ATTENDANCE: &str = spec::ATTENDANCE.file;
const ATTENDANCE_DETAIL: &str = spec::FULL_ATTENDANCE.file;
const CALENDAR: &str = spec::ACADEMIC_CALENDAR.file;
const TIMETABLE: &str = spec::TIMETABLE.file;
const SEMESTERS: &str = spec::SEMESTERS.file;
const FNV_OFFSET_FOR_TESTS: u64 = 0xcbf2_9ce4_8422_2325;

/// Monday 2025-07-07, the default calendar's first class day.
fn d0() -> i32 {
    records::epoch_day("2025-07-07").unwrap()
}

fn iso(day: i32) -> String {
    vtop_proto::dates::iso_date(i64::from(day))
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

fn attendance(semester: &str, courses: Vec<Value>) -> Value {
    json!({"records": courses, "semester_id": semester, "update_time": 1})
}

fn history(classes: &[(i32, &str, &str, &str)]) -> Value {
    let records: Vec<Value> = classes
        .iter()
        .map(|&(day, time, status, slot)| {
            json!({"serial": "1", "date": dmy(day), "slot": slot, "day_time": format!("MON / {time}"), "status": status, "remark": ""})
        })
        .collect();
    json!({"records": records, "semester_id": "AP2", "update_time": 1, "course_id": "", "course_type": ""})
}

fn runs(
    runs: &[(i32, &'static str)],
    slot: &'static str,
) -> Vec<(i32, &'static str, &'static str, &'static str)> {
    runs.iter()
        .flat_map(|&(n, status)| (0..n).map(move |_| status))
        .enumerate()
        .map(|(i, status)| (d0() + i as i32, "08:00-08:50", status, slot))
        .collect()
}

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

fn general_outing(records: Vec<Value>) -> Value {
    json!({"student": null, "notice": "", "records": records,
        "out_hours": [], "in_hours": [], "place_max_length": 0, "purpose_max_length": 0,
        "max_days_ahead": 0, "max_days_away": 0, "update_time": 1})
}

fn weekend_outing(records: Vec<Value>) -> Value {
    json!({"student": null, "notice": "", "records": records,
        "places": [], "time_slots": [], "purpose_max_length": 0, "max_days_ahead": 0,
        "weekdays": [], "update_time": 1})
}

fn general(day: i32, to: i32, status: &str, place: &str) -> Value {
    json!({"serial": "1", "place": place, "purpose": "home", "from_date": iso(day), "from_time": "09:00 AM",
        "to_date": iso(to), "to_time": "06:00 PM", "status": status, "pass_id": "", "cancel_id": ""})
}

fn weekend(day: i32, status: &str, place: &str) -> Value {
    json!({"serial": "1", "hostel_block": "", "room_number": "", "place": place, "purpose": "",
        "time_slot": "", "date": iso(day), "status": status, "pass_id": "", "cancel_id": ""})
}

fn grades_with_totals(courses: &[(&str, &str, &str)]) -> Value {
    let courses: Vec<Value> = courses
        .iter()
        .map(|&(code, total, grade)| {
            json!({"serial": "1", "course_code": code, "course_title": code, "course_type": "Theory Only",
                "grading_type": "RG", "grand_total": total, "grade": grade, "course_id": format!("AP2_{code}")})
        })
        .collect();
    json!({"courses": courses, "semesters": [], "semester_id": "AP2", "update_time": 1})
}

fn grades(courses: &[(&str, &str)]) -> Value {
    let with_totals: Vec<(&str, &str, &str)> = courses.iter().map(|&(c, g)| (c, "90", g)).collect();
    grades_with_totals(&with_totals)
}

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

fn exam_days(days: &[Option<i32>]) -> Value {
    let records: Vec<Value> = days
        .iter()
        .enumerate()
        .map(|(i, day)| {
            json!({"serial": "1", "slot": "A1", "course_name": format!("C{i}"), "course_code": format!("C{i}"),
                "course_type": "ETH", "course_id": "", "exam_date": day.map_or_default(dmy),
                "exam_session": "FN", "reporting_time": "", "exam_time": "09:30 AM - 11:00 AM",
                "venue": "AB1-101", "seat_location": "", "seat_no": ""})
        })
        .collect();
    json!({"exams": [{"exam_type": "CAT1", "records": records}], "semester_id": "AP2", "update_time": 1})
}

const HOSTEL_DAY: [(&str, &str); 9] = [
    ("06:27:00", "MH2-FACE-OUT-3"),
    ("07:27:00", "MH2-FACE-IN-4"),
    ("09:55:00", "MH2-FACE-OUT-3"),
    ("10:48:00", "CB-214-FACE"),
    ("10:58:00", "MH2-FACE-IN-4"),
    ("13:37:00", "MH2-FACE-OUT-3"),
    ("14:14:00", "MH2-FACE-IN-4"),
    ("17:37:00", "MH2-FACE-OUT-3"),
    ("19:1", "MH2-FACE-IN-4"),
];

struct Fixture {
    files: RefCell<HashMap<String, Value>>,
    today: i32,
}

impl Fixture {
    fn new() -> Self {
        let fixture = Self {
            files: RefCell::new(HashMap::new()),
            today: records::epoch_day("2026-12-03").unwrap(),
        };
        fixture.write(
            SEMESTERS,
            &json!({"semesters": [{"id": "AP2", "name": "Fall Semester 2025-26"},
                {"id": "AP1", "name": "Winter Semester 2024-25"}], "update_time": 1}),
        );
        fixture.page(
            CALENDAR,
            &calendar(d0()..d0() + 60, &[(d0() + 70, "Final Assessment Test")]),
        );
        fixture
    }

    fn write(&self, path: &str, value: &Value) {
        self.files
            .borrow_mut()
            .insert(path.to_string(), value.clone());
    }

    fn remove(&self, path: &str) {
        self.files.borrow_mut().remove(path);
    }

    fn read<T: serde::de::DeserializeOwned>(&self, path: &str) -> Option<T> {
        let files = self.files.borrow();
        serde_json::from_value(files.get(path)?.clone()).ok()
    }

    fn page(&self, file: &str, value: &Value) {
        self.write(&format!("{PAGES}/AP2/{file}"), value);
    }

    fn shared(&self, file: &str, value: &Value) {
        self.write(&format!("{PAGES}/{file}"), value);
    }

    fn history(&self, key: &str, classes: &[(i32, &str, &str, &str)]) {
        self.page(
            &format!("{ATTENDANCE_DETAIL}/{key}.json"),
            &history(classes),
        );
    }

    fn punches(&self, day: i32, list: &[(&str, &str)]) {
        self.punches_at(day, i64::from(day + 1) * 86_400, list);
    }

    fn punches_at(&self, day: i32, update_time: i64, list: &[(&str, &str)]) {
        let records: Vec<Value> = list
            .iter()
            .map(|&(time, venue)| {
                json!({"serial": "1", "punch_date": "", "punch_time": time, "venue": venue})
            })
            .collect();
        self.shared(
            &format!("biometric/{day}.json"),
            &json!({"records": records, "requested_date": "", "update_time": update_time}),
        );
    }

    fn calendar_ending_after_today(&self) -> i32 {
        let today = self.today;
        self.page(
            CALENDAR,
            &calendar(
                today - 40..today - 1,
                &[(today + 20, "Final Assessment Test")],
            ),
        );
        today
    }

    fn biometric_map(&self) -> HashMap<i32, BiometricDay> {
        let files = self.files.borrow();
        let prefix = format!("{PAGES}/biometric/");
        let mut out = HashMap::new();
        for (path, value) in files.iter() {
            if let Some(day) = path
                .strip_prefix(&prefix)
                .and_then(|rest| rest.strip_suffix(".json"))
                .and_then(|s| s.parse::<i32>().ok())
                && let Ok(data) = serde_json::from_value::<BiometricData>(value.clone())
            {
                out.insert(day, BiometricDay::new(day, &data));
            }
        }
        out
    }

    fn missing_days(&self) -> Vec<i32> {
        let cal: Option<AcademicCalendarData> = self.read(&format!("{PAGES}/AP2/{CALENDAR}"));
        missing_biometric_days(cal.as_ref(), self.today, &self.biometric_map())
    }

    fn cached_wrapped(&self) -> Option<WrappedReport> {
        let list: SemesterData = self.read(SEMESTERS)?;
        let semester_id = "AP2";
        let semester_name = list
            .semesters
            .iter()
            .find(|s| s.id == semester_id)
            .map(|s| s.name.as_str())
            .unwrap_or_default();
        let calendar: AcademicCalendarData =
            self.read(&format!("{PAGES}/{semester_id}/{CALENDAR}"))?;
        let attendance_data: Option<AttendanceData> =
            self.read(&format!("{PAGES}/{semester_id}/{ATTENDANCE}"));
        let mut histories: HashMap<String, Vec<AttendedClass>> = HashMap::new();
        if let Some(att) = &attendance_data {
            for course in Attendance::from(att.clone()).courses {
                if let Some(full) = self.read::<FullAttendanceData>(&format!(
                    "{PAGES}/{semester_id}/{ATTENDANCE_DETAIL}/{}.json",
                    course.key
                )) {
                    histories.insert(
                        course.key.clone(),
                        AttendanceDetail::new(course, full, Vec::new()).classes,
                    );
                }
            }
        }
        let timetable: Option<TimetableData> =
            self.read(&format!("{PAGES}/{semester_id}/{TIMETABLE}"));
        let grade_history = self
            .read::<GradeHistoryData>(&format!("{PAGES}/grade_history.json"))
            .map(GradeHistory::from);
        let own_grades = self
            .read::<GradeViewData>(&format!("{PAGES}/{semester_id}/grades.json"))
            .map(|d| Grades::new(d, semester_id));
        let prev = previous_semester(&list, semester_id);
        let previous_attendance: Option<AttendanceData> = prev
            .as_ref()
            .and_then(|(id, _)| self.read(&format!("{PAGES}/{id}/{ATTENDANCE}")));
        let exams = self
            .read::<ExamScheduleData>(&format!("{PAGES}/{semester_id}/exam_schedule.json"))
            .map(|d| Exams::new(d, (self.today, 0)));
        let marks = self
            .read::<MarksData>(&format!("{PAGES}/{semester_id}/marks.json"))
            .map(|d| Marks::new(d, &HashMap::new()));
        let general_outing: Option<GeneralOutingData> =
            self.read(&format!("{PAGES}/outing_general.json"));
        let weekend_outing: Option<WeekendOutingData> =
            self.read(&format!("{PAGES}/outing_weekend.json"));
        let biometric_days = self.biometric_map();
        build(&WrappedInputs {
            semester_id,
            semester_name,
            today: self.today,
            regno: "",
            calendar: &calendar,
            attendance: attendance_data.as_ref(),
            histories: &histories,
            timetable: timetable.as_ref(),
            grade_history: grade_history.as_ref(),
            own_grades: own_grades.as_ref(),
            previous_semester_name: prev.as_ref().map(|(_, name)| name.as_str()),
            previous_attendance: previous_attendance.as_ref(),
            exams: exams.as_ref(),
            marks: marks.as_ref(),
            general_outing: general_outing.as_ref(),
            weekend_outing: weekend_outing.as_ref(),
            biometric_days: &biometric_days,
        })
    }

    fn report(&self) -> WrappedReport {
        self.cached_wrapped().expect("a report")
    }
}

fn kinds(by_kind: &[WrappedKindCount]) -> Vec<(&str, i32)> {
    by_kind.iter().map(|k| (k.kind.as_str(), k.count)).collect()
}

fn t(report: &WrappedReport, grades: bool) -> WrappedTitle {
    title(&traits(report), grades, true)
}

fn titles(tape: &WrappedMixtape) -> Vec<&str> {
    tape.tracks.iter().map(|t| t.title.as_str()).collect()
}

#[test]
fn calendar_gates_and_opening_facts() {
    let fixture = Fixture::new();
    let today = fixture.today;

    // Classes still running or ended yesterday: none.
    fixture.page(CALENDAR, &calendar(today - 5..=today + 1, &[]));
    assert_eq!(fixture.cached_wrapped(), None);
    fixture.page(CALENDAR, &calendar(today - 5..today, &[]));
    assert_eq!(fixture.cached_wrapped(), None);

    // No instructional days or missing calendar: none.
    fixture.page(CALENDAR, &calendar([], &[(d0(), "Holiday")]));
    assert_eq!(fixture.cached_wrapped(), None);
    assert!(fixture.missing_days().is_empty());
    fixture.remove(&format!("{PAGES}/AP2/{CALENDAR}"));
    assert_eq!(fixture.cached_wrapped(), None);

    // Window end tracks latest listed entry after classes end.
    fixture.page(
        CALENDAR,
        &calendar(today - 5..today - 1, &[(today + 3, "CAT - I")]),
    );
    let report = fixture.report();
    assert_eq!(
        (report.first_day, report.last_day, report.window_end),
        (today - 5, today - 2, today + 3)
    );

    // Opening facts count distinct courses and weekday holidays (skipping Sunday holiday d0+6).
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
        (
            report.semester_id.as_str(),
            report.semester_name.as_str(),
            report.courses,
            report.class_day_count,
            report.holidays
        ),
        ("AP2", "Fall Semester 2025-26", 2, 5, 1)
    );
    assert_eq!(report.class_days, (d0()..d0() + 5).collect::<Vec<_>>());
}

#[test]
fn attendance_pooling_top_never_missed_and_receipt_lines() {
    let fixture = Fixture::new();

    // Pooled percentage rounds up (41/46 = 89.13 -> 90).
    fixture.page(
        ATTENDANCE,
        &attendance(
            "AP2",
            vec![
                course("CSE1001", "ETH", 31, 34),
                course("MAT1001", "ETH", 10, 12),
            ],
        ),
    );
    let facts = fixture.report().attendance.unwrap();
    assert_eq!((facts.percent, facts.attended, facts.counted), (90, 41, 46));

    // Zero-counted courses skipped from best/least/receipt; all-zero yields None (no div-by-zero).
    fixture.page(
        ATTENDANCE,
        &attendance("AP2", vec![course("PHY1001", "ETH", 0, 0)]),
    );
    assert_eq!(fixture.report().attendance, None);

    // Top courses ordered by percent then attended (pooling theory+lab), zero-counted skipped,
    // and receipt lines preserve theory vs lab parts.
    fixture.page(
        ATTENDANCE,
        &attendance(
            "AP2",
            vec![
                course("CSE1001", "ETH", 18, 20),
                course("MAT1001", "ETH", 10, 10),
                course("PHY1001", "ETH", 0, 0),
                course("CHY1001", "ETH", 30, 30),
                course("CHY1001", "ELA", 20, 20),
                course("ENG1001", "ETH", 15, 20),
                course("ECE1001", "ETH", 27, 30),
            ],
        ),
    );
    let facts = fixture.report().attendance.unwrap();
    let top: Vec<(&str, i32)> = facts
        .top
        .iter()
        .map(|c| (c.name.as_str(), c.percent))
        .collect();
    assert_eq!(
        top,
        [
            ("CHY1001 name", 100),
            ("MAT1001 name", 100),
            ("ECE1001 name", 90)
        ]
    );
    assert_eq!(
        (
            facts.best.as_str(),
            facts.best_percent,
            facts.least.as_str(),
            facts.least_percent
        ),
        ("CHY1001 name", 100, "ENG1001 name", 75)
    );

    // Top leaves out least when only two courses exist.
    fixture.page(
        ATTENDANCE,
        &attendance(
            "AP2",
            vec![
                course("CSE1001", "ETH", 18, 20),
                course("MAT1001", "ETH", 10, 10),
            ],
        ),
    );
    let two = fixture.report().attendance.unwrap();
    assert_eq!((two.top.len(), two.least.as_str()), (1, "CSE1001 name"));

    // Never-missed requires all parts at 100% and >0 classes; receipt keeps each part.
    fixture.page(
        ATTENDANCE,
        &attendance(
            "AP2",
            vec![
                course("CSE1001", "ETH", 20, 20),
                course("CSE1001", "ELA", 18, 20),
                course("MAT1001", "ETH", 20, 20),
                course("MAT1001", "ELA", 20, 20),
                course("PHY1001", "ETH", 0, 0),
            ],
        ),
    );
    let report = fixture.report();
    assert_eq!(report.never_missed, ["MAT1001 name"]);
    let lines: Vec<(bool, i32, i32)> = report
        .attendance
        .unwrap()
        .lines
        .iter()
        .map(|l| (l.lab, l.attended, l.percent))
        .collect();
    assert_eq!(
        lines,
        [
            (false, 20, 100),
            (true, 18, 90),
            (false, 20, 100),
            (true, 20, 100)
        ]
    );
}

#[test]
fn streak_order_offset_threshold_and_perfect_weeks() {
    let fixture = Fixture::new();
    let d = d0();
    assert_eq!(vtop_proto::dates::weekday(i64::from(d)).mon0(), 0);

    // Across courses in time order (Not Posted ignored, On Duty counts).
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

    // Offset and total among posted classes + perfect weeks (skipping unposted/absent weeks).
    fixture.page(
        ATTENDANCE,
        &attendance("AP2", vec![course("CSE1001", "ETH", 4, 6)]),
    );
    fixture.history(
        "CSE1001.theory",
        &[
            (d, "08:00-08:50", "Absent", "A1"),
            (d + 7, "08:00-08:50", "Present", "A1"),
            (d + 8, "08:00-08:50", "Not Posted", "A1"),
            (d + 9, "08:00-08:50", "Present", "A1"),
            (d + 10, "08:00-08:50", "On Duty", "A1"),
            (d + 10, "10:00-10:50", "Present", "A1"),
            (d + 10, "11:00-11:50", "Present", "A1"),
            (d + 14, "08:00-08:50", "Not Posted", "A1"),
            (d + 21, "08:00-08:50", "Absent", "A1"),
            (d + 26, "08:00-08:50", "Present", "A1"),
        ],
    );
    let streak = fixture.report().streak.unwrap();
    assert_eq!(
        (
            streak.length,
            streak.offset,
            streak.total,
            streak.first_day,
            streak.last_day,
            streak.perfect_weeks
        ),
        (5, 1, 8, d + 7, d + 10, 1)
    );

    // Needs 5 in a row: 4 present + absent is None; adding 5 present yields length 5.
    let mut short = runs(&[(4, "Present"), (1, "Absent")], "A1");
    fixture.history("CSE1001.theory", &short);
    assert_eq!(fixture.report().streak, None);
    for n in 5..10 {
        short.push((d + n, "08:00-08:50", "Present", "A1"));
    }
    fixture.history("CSE1001.theory", &short);
    assert_eq!(fixture.report().streak.unwrap().length, 5);
}

#[test]
fn comeback_needs_twenty_classes_and_five_points() {
    let fixture = Fixture::new();
    fixture.page(
        ATTENDANCE,
        &attendance("AP2", vec![course("CSE1001", "ETH", 17, 23)]),
    );
    // 17 of 23 is 74% (+4 from 70%): not enough.
    fixture.history(
        "CSE1001.theory",
        &runs(&[(6, "Absent"), (17, "Present")], "A1"),
    );
    assert_eq!(fixture.report().comeback, None);
    // 69 of 75 is 92%: comeback from 70% on day 19.
    fixture.history(
        "CSE1001.theory",
        &runs(&[(6, "Absent"), (69, "Present")], "A1"),
    );
    let comeback = fixture.report().comeback.unwrap();
    assert_eq!(
        (
            comeback.low_percent,
            comeback.low_day,
            comeback.final_percent
        ),
        (70, d0() + 19, 92)
    );
}

#[test]
fn close_call_cases() {
    #[expect(clippy::type_complexity, reason = "table of close-call cases")]
    let cases: &[(
        &str,
        &str,
        &str,
        i32,
        i32,
        &[(i32, &'static str)],
        &'static str,
        Option<(i32, Option<i32>, i32, i32)>,
    )] = &[
        // 12/16 = 75% with 0 spare, ends at 20/24 = 84%.
        (
            "tightest",
            "ETH",
            "CSE1001.theory",
            20,
            24,
            &[(12, "Present"), (4, "Absent"), (8, "Present")],
            "A1",
            Some((15, Some(0), 75, 84)),
        ),
        // 30/30: room to spare -> None.
        (
            "room",
            "ETH",
            "CSE1001.theory",
            30,
            30,
            &[(30, "Present")],
            "A1",
            None,
        ),
        // Under 75% (6/12 = 50%), ends at 8/14 = 58% -> spare is None.
        (
            "below-75",
            "ETH",
            "CSE1001.theory",
            8,
            14,
            &[(6, "Present"), (6, "Absent"), (2, "Present")],
            "A1",
            Some((11, None, 50, 58)),
        ),
        // Lab counts as 2 units: 10/12 at 6th session has 0 spare.
        (
            "lab-two",
            "ELA",
            "CSE1001.lab",
            22,
            24,
            &[(5, "Present"), (1, "Absent"), (6, "Present")],
            "L1+L2",
            Some((5, Some(0), 84, 92)),
        ),
        // 9/10 = 90%: 2 to spare -> skipped.
        (
            "two-spare",
            "ETH",
            "CSE1001.theory",
            19,
            20,
            &[(9, "Present"), (1, "Absent"), (10, "Present")],
            "A1",
            None,
        ),
        // 9/11 = 82%: 1 to spare -> shown.
        (
            "one-spare",
            "ETH",
            "CSE1001.theory",
            19,
            21,
            &[(9, "Present"), (2, "Absent"), (10, "Present")],
            "A1",
            Some((10, Some(1), 82, 91)),
        ),
    ];

    for &(label, kind, key, att, total, seq, slot, expected) in cases {
        let fixture = Fixture::new();
        fixture.page(
            ATTENDANCE,
            &attendance("AP2", vec![course("CSE1001", kind, att, total)]),
        );
        fixture.history(key, &runs(seq, slot));
        let got = fixture
            .report()
            .close_call
            .map(|c| (c.day - d0(), c.spare, c.percent, c.final_percent));
        assert_eq!(got, expected, "{label}");
    }
}

#[test]
fn habits_weekdays_early_slots_quietest_and_day_half() {
    let fixture = Fixture::new();
    let d = d0();

    // Worst weekday, early %, and first/last timetable slot days.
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
        &attendance(
            "AP2",
            vec![
                course("CSE1001", "ETH", 3, 6),
                course("CSE1001", "ELA", 2, 2),
            ],
        ),
    );
    fixture.history(
        "CSE1001.theory",
        &[
            (d, "08:00-08:50", "Absent", "A1"),
            (d, "18:00-18:50", "Present", "B1"),
            (d + 7, "08:00-08:50", "Absent", "A1"),
            (d + 7, "18:00-18:50", "Present", "B1"),
            (d + 1, "08:00-08:50", "Present", "C1"),
            (d + 2, "10:00-10:50", "Absent", "C1"),
            (d + 3, "08:30-09:20", "Present", "C1"),
            (d + 6, "08:00-08:50", "Present", "C1"),
        ],
    );
    fixture.history(
        "CSE1001.lab",
        &[(d + 13, "14:00-15:40", "Present", "L1+L2")],
    );
    let report = fixture.report();
    let habits = report.habits.unwrap();
    assert_eq!(
        (
            habits.worst_weekday,
            habits.worst_weekday_misses,
            habits.misses,
            habits.early_percent,
            habits.early_classes,
            habits.early_attended,
            habits.first_slot_days,
            habits.last_slot_days
        ),
        (Some(0), 2, 3, Some(60), 5, 3, 2, 2)
    );
    assert_eq!(habits.misses_by_weekday, [2, 0, 1, 0, 0, 0, 0]);
    // Sunday has 1 theory + 2 lab units = 3.
    assert_eq!(
        report.time.unwrap().classes_by_weekday,
        [2, 1, 0, 1, 0, 0, 3]
    );

    // Quietest weekday ignores days seen fewer than 3 times.
    let quiet = Fixture::new();
    let mut classes = Vec::new();
    for week in 0..3 {
        let monday = d + 7 * week;
        for time in ["08:00-08:50", "09:00-09:50", "10:00-10:50"] {
            classes.push((monday, time, "Present", "A1"));
        }
        classes.push((monday + 1, "08:00-08:50", "Present", "A1"));
    }
    classes.push((d + 2, "08:00-08:50", "Present", "A1"));
    classes.push((d + 9, "08:00-08:50", "Absent", "A1"));
    quiet.page(
        ATTENDANCE,
        &attendance("AP2", vec![course("CSE1001", "ETH", 13, 14)]),
    );
    quiet.history("CSE1001.theory", &classes);
    let h = quiet.report().habits.unwrap();
    assert_eq!(
        (h.classes_per_day_tenths.as_slice(), h.quietest_weekday),
        (&[30, 10, 0, 0, 0, 0, 0][..], Some(1))
    );

    // Day-half skew: 70% afternoon shown; 50/50 mixed skipped.
    let day_half = |seq: &[(i32, &'static str)]| {
        let f = Fixture::new();
        let total = seq.iter().map(|r| r.0).sum();
        f.page(
            ATTENDANCE,
            &attendance("AP2", vec![course("CSE1001", "ETH", total, total)]),
        );
        let list: Vec<_> = seq
            .iter()
            .flat_map(|&(n, time)| (0..n).map(move |_| time))
            .enumerate()
            .map(|(i, time)| (d0() + i as i32, time, "Present", "A1"))
            .collect();
        f.history("CSE1001.theory", &list);
        f.report().day_half
    };
    let half = day_half(&[(3, "08:00-08:50"), (7, "14:00-14:50")]).unwrap();
    assert_eq!(
        (
            half.morning,
            half.percent,
            half.classes,
            half.total,
            half.by_hour.len(),
            half.by_hour[0],
            half.by_hour[6]
        ),
        (false, 70, 7, 10, 11, 3, 7)
    );
    assert_eq!(day_half(&[(5, "08:00-08:50"), (5, "14:00-14:50")]), None);
}

#[test]
fn room_and_faculty_by_attended_classes() {
    let fixture = Fixture::new();
    let d = d0();
    fixture.page(
        TIMETABLE,
        &timetable(&[
            (
                "MON",
                "A1",
                "CSE1001",
                "Theory",
                "08:00",
                "08:50",
                "101",
                "AB1",
                "FAC ONE - SCOPE",
            ),
            (
                "TUE",
                "L1",
                "CSE1001",
                "Lab",
                "10:00",
                "10:50",
                "202",
                "AB2",
                "FAC TWO - SCOPE",
            ),
            (
                "TUE",
                "L2",
                "CSE1001",
                "Lab",
                "10:51",
                "11:40",
                "202",
                "AB2",
                "FAC TWO - SCOPE",
            ),
        ]),
    );
    fixture.page(
        ATTENDANCE,
        &attendance(
            "AP2",
            vec![
                course("CSE1001", "ETH", 3, 4),
                course("CSE1001", "ELA", 4, 4),
            ],
        ),
    );
    fixture.history(
        "CSE1001.theory",
        &[
            (d, "08:00-08:50", "Present", "A1"),
            (d + 7, "08:00-08:50", "Present", "A1"),
            (d + 14, "08:00-08:50", "On Duty", "A1"),
            (d + 21, "08:00-08:50", "Absent", "A1"),
        ],
    );
    fixture.history(
        "CSE1001.lab",
        &[
            (d + 1, "10:00-11:40", "Present", "L1+L2"),
            (d + 8, "10:00-11:40", "Present", "L1+L2"),
        ],
    );
    let report = fixture.report();
    let places = report.places.unwrap();
    assert_eq!(
        (
            places.room.as_deref(),
            places.room_minutes,
            places.faculty.as_deref(),
            places.faculty_minutes
        ),
        (Some("AB2-202"), 200, Some("Fac Two"), 200)
    );
    let time = report.time.unwrap();
    assert_eq!(
        (
            time.classes,
            time.minutes,
            time.lab_minutes,
            time.busiest_weekday
        ),
        (5, 350, 200, 1)
    );
}

#[test]
fn marks_cat_change_single_cat_full_marks_and_assessments() {
    let fixture = Fixture::new();

    // Two-CAT change averages courses with both; single-CAT course can still win best_cat.
    fixture.page(
        "marks.json",
        &marks_page(&[
            (
                "CSE1001",
                &[
                    ("Continuous Assessment Test - I", "30"),
                    ("Continuous Assessment Test - II", "40"),
                ],
            ),
            ("MAT1001", &[("CAT1", "25"), ("CAT2", "30")]),
            ("PHY1001", &[("CAT-1", "45")]),
        ]),
    );
    let marks = fixture.report().marks.unwrap();
    assert_eq!(marks.cat_change, Some(15));
    assert_eq!(
        marks.most_improved,
        Some(WrappedRise {
            course: "CSE1001 name".into(),
            points: 20
        })
    );
    assert_eq!(
        marks.best_cat,
        Some(WrappedCat {
            course: "PHY1001 name".into(),
            exam: "CAT-I".into(),
            percent: 90
        })
    );
    assert_eq!(marks.best_course, None);

    // Most improved still shows when the average fell, and disappears when every course fell.
    fixture.page(
        "marks.json",
        &marks_page(&[
            ("CSE1001", &[("CAT1", "20"), ("CAT2", "35")]),
            ("MAT1001", &[("CAT1", "45"), ("CAT2", "20")]),
            ("PHY1001", &[("CAT1", "40"), ("CAT2", "30")]),
        ]),
    );
    let dip = fixture.report().marks.unwrap();
    assert_eq!(
        (
            dip.cat_change,
            dip.most_improved.map(|r| (r.course, r.points))
        ),
        (Some(-13), Some(("CSE1001 name".into(), 30)))
    );
    fixture.page(
        "marks.json",
        &marks_page(&[("CSE1001", &[("CAT1", "40"), ("CAT2", "30")])]),
    );
    assert_eq!(fixture.report().marks.unwrap().most_improved, None);

    // Single CAT (freshers' semester) is named "CAT" with no change.
    fixture.page(
        "marks.json",
        &marks_page(&[
            (
                "SWE1004",
                &[("CAT", "33.0"), ("QUIZ1", "13.0"), ("FAT", "48.0")],
            ),
            ("ECE1005", &[("Assignment 1", "10.0"), ("CAT", "45.0")]),
        ]),
    );
    let single = fixture.report().marks.unwrap();
    assert_eq!(
        (single.best_cat, single.cat_change, single.most_improved),
        (
            Some(WrappedCat {
                course: "ECE1005 name".into(),
                exam: "CAT".into(),
                percent: 90
            }),
            None,
            None
        )
    );

    // Full marks & assessments by kind (re-evaluation ignored, unposted skipped).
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
    let report = fixture.report();
    let full = report.full_marks.unwrap();
    assert_eq!(
        (
            full.count,
            full.of,
            full.top_course.as_deref(),
            full.top_count
        ),
        (3, 4, Some("CSE1001 name"), 2)
    );
    assert_eq!(kinds(&full.by_kind), [("quizzes", 2), ("CATs", 1)]);
    let a = report.assessments.unwrap();
    assert_eq!(
        (a.total, kinds(&a.by_kind)),
        (4, vec![("quizzes", 2), ("CATs", 1), ("assignments", 1)])
    );

    // Empty / non-max edges return None.
    fixture.page(
        "marks.json",
        &marks_page(&[("CSE1001", &[("QUIZ1", "20")])]),
    );
    assert_eq!(fixture.report().full_marks, None);
    fixture.page("marks.json", &marks_page(&[("CSE1001", &[("QUIZ1", "")])]));
    assert_eq!(fixture.report().assessments, None);
}

#[test]
fn cat_and_assessment_title_classifiers() {
    for (title, exam) in [
        ("CAT", Some("CAT")),
        ("cat ", Some("CAT")),
        ("CAT1", Some("CAT-I")),
        ("CAT-1", Some("CAT-I")),
        ("CAT - 1", Some("CAT-I")),
        ("CAT I", Some("CAT-I")),
        ("CAT-II", Some("CAT-II")),
        ("CAT 2 (Theory)", Some("CAT-II")),
        ("Continuous Assessment Test - I", Some("CAT-I")),
        ("Continuous Assessment Test \u{2013} II", Some("CAT-II")),
        ("Continuous Assessment Test", Some("CAT")),
        ("Category test", None),
        ("QUIZ1", None),
        ("Digital Assessment-1", None),
    ] {
        assert_eq!(cat_of(title).as_deref(), exam, "{title}");
    }

    for (title, kind) in [
        ("QUIZ1", "quizzes"),
        ("CAT1", "CATs"),
        ("CAT2", "CATs"),
        ("FAT", "FATs"),
        ("Experiment-3", "lab experiments"),
        ("Exp1+2", "lab experiments"),
        ("Exp1+10", "lab experiments"),
        ("Final LAB Report", "lab experiments"),
        ("Digital Assessment-2", "digital assessments"),
        ("DA-1", "digital assessments"),
        ("First Review", "reviews and reports"),
        ("Final Review", "reviews and reports"),
        ("Project Report", "reviews and reports"),
        ("ASSIGNMENT", "assignments"),
        ("Assignment", "assignments"),
        ("Viva", "other"),
    ] {
        assert_eq!(assessment_kind(title), kind, "{title}");
    }
}

#[test]
fn exams_and_crunch_respect_dates_venues_and_thresholds() {
    let fixture = Fixture::new();
    let paper = |code: &str, date: &str, venue: &str, time: &str| {
        json!({"serial": "1", "slot": "A1", "course_name": code, "course_code": code, "course_type": "ETH",
            "course_id": "", "exam_date": date, "exam_session": "FN", "reporting_time": "",
            "exam_time": time, "venue": venue, "seat_location": "", "seat_no": ""})
    };
    let timed = "09:30 AM - 11:00 AM";

    // Timed vs default durations (90m CAT, 180m FAT) and top venue (ignoring "-").
    fixture.page(
        "exam_schedule.json",
        &json!({"exams": [
            {"exam_type": "CAT1", "records": [paper("A", "01-Aug-2025", "AB1-101", timed), paper("B", "01-Aug-2025", "AB1-102", "")]},
            {"exam_type": "CAT2", "records": [paper("A", "01-Aug-2025", "AB1-102", timed)]},
            {"exam_type": "FAT", "records": [paper("A", "01-Aug-2025", "-", ""), paper("B", "01-Aug-2025", "-", "02:00 PM - 05:30 PM")]},
        ], "semester_id": "AP2", "update_time": 1}),
    );
    let exams = fixture.report().exams.unwrap();
    assert_eq!(
        (
            exams.cats,
            exams.fats,
            exams.top_venue.as_deref(),
            exams.minutes
        ),
        (3, 2, Some("AB1-102"), 90 + 90 + 90 + 180 + 210)
    );

    // Future papers and today's papers are excluded from exams and crunch.
    let today = fixture.calendar_ending_after_today();
    fixture.page(
        "exam_schedule.json",
        &json!({"exams": [
            {"exam_type": "CAT", "records": [paper("A", &dmy(today - 30), "AB1-101", timed), paper("B", &dmy(today - 29), "AB1-101", timed)]},
            {"exam_type": "FAT", "records": [paper("A", &dmy(today), "AB2-201", timed), paper("B", &dmy(today + 3), "AB2-201", timed)]},
        ], "semester_id": "AP2", "update_time": 1}),
    );
    let sat = fixture.report().exams.unwrap();
    assert_eq!(
        (sat.cats, sat.fats, sat.top_venue.as_deref()),
        (2, 0, Some("AB1-101"))
    );
    fixture.page(
        "exam_schedule.json",
        &json!({"exams": [{"exam_type": "FAT", "records": [paper("A", &dmy(today + 3), "AB2-201", timed)]}],
            "semester_id": "AP2", "update_time": 1}),
    );
    assert_eq!(fixture.report().exams, None);

    // Crunch week: finds busiest 7-day window, needs >=3 dated past papers.
    let d = today - 30;
    fixture.page(
        "exam_schedule.json",
        &exam_days(&[Some(d), Some(d + 2), Some(d + 2), Some(d + 5), Some(d + 20)]),
    );
    let c = fixture.report().crunch.unwrap();
    assert_eq!(
        (
            c.papers,
            c.first_day,
            c.last_day,
            c.most_in_a_day,
            c.most_day,
            c.exam_days,
            c.by_day.as_slice()
        ),
        (4, d, d + 6, 2, d + 2, 4, &[1, 0, 2, 0, 0, 1, 0][..])
    );
    fixture.page("exam_schedule.json", &exam_days(&[Some(d), Some(d + 1)]));
    assert_eq!(fixture.report().crunch, None);
    fixture.page(
        "exam_schedule.json",
        &exam_days(&[Some(today - 3), Some(today - 2), None, Some(today)]),
    );
    assert_eq!(fixture.report().crunch, None);
}

#[test]
fn grades_and_s_record_rules() {
    let fixture = Fixture::new();

    // Unposted grades and missing semester in history -> both None.
    fixture.shared(
        "grade_history.json",
        &grade_history(&[("OLD1001", "4", "A", "Apr-2025")], "9", "4"),
    );
    fixture.page("grades.json", &grades(&[("CSE1001", "-"), ("MAT1001", "")]));
    let report = fixture.report();
    assert_eq!((report.grades, report.cgpa), (None, None));

    // Posted grades compute GPA and mix.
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
    let g = fixture.report().grades.unwrap();
    assert_eq!(
        (g.gpa, g.s_count, g.mix),
        (
            9.5,
            1,
            vec![
                GradeCount {
                    grade: "S".into(),
                    count: 1
                },
                GradeCount {
                    grade: "A".into(),
                    count: 1
                },
            ]
        )
    );

    // S-record must strictly beat earlier semesters and ignores later semesters.
    let earlier = [
        ("OLD1001", "3", "S", "Apr-2025"),
        ("OLD1002", "3", "S", "Apr-2025"),
        ("OLD1003", "3", "A", "Apr-2025"),
    ];
    let tie: Vec<_> = earlier
        .iter()
        .copied()
        .chain([
            ("CSE1001", "3", "S", "Nov-2025"),
            ("MAT1001", "3", "S", "Nov-2025"),
        ])
        .collect();
    fixture.shared("grade_history.json", &grade_history(&tie, "9", "15"));
    fixture.page(
        "grades.json",
        &grades(&[("CSE1001", "S"), ("MAT1001", "S")]),
    );
    assert!(!fixture.report().grades.unwrap().s_record);

    fixture.shared(
        "grade_history.json",
        &grade_history(
            &[
                ("OLD1001", "3", "S", "Apr-2025"),
                ("CSE1001", "3", "S", "Nov-2025"),
                ("MAT1001", "3", "S", "Nov-2025"),
                ("NEW1001", "3", "S", "Apr-2026"),
                ("NEW1002", "3", "S", "Apr-2026"),
                ("NEW1003", "3", "S", "Apr-2026"),
            ],
            "10",
            "18",
        ),
    );
    assert!(fixture.report().grades.unwrap().s_record);

    // Backfills grades and CGPA from grade_history when grades.json is absent.
    fixture.remove(&format!("{PAGES}/AP2/grades.json"));
    fixture.page(
        ATTENDANCE,
        &attendance(
            "AP2",
            vec![
                course("CSE1001", "ETH", 20, 20),
                course("MAT1001", "ETH", 20, 20),
            ],
        ),
    );
    fixture.shared(
        "grade_history.json",
        &grade_history(
            &[
                ("OLD1001", "4", "S", "Apr-2025"),
                ("CSE1001", "4", "S", "Nov-2025"),
                ("MAT1001", "4", "B", "Nov-2025"),
            ],
            "9.33",
            "12",
        ),
    );
    let report = fixture.report();
    let g = report.grades.unwrap();
    let c = report.cgpa.unwrap();
    assert_eq!(
        (
            g.gpa,
            g.s_count,
            c.before,
            c.after,
            c.credits_semester,
            c.credits_total
        ),
        (9.0, 1, Some(10.0), 9.33, 8.0, 12.0)
    );
}

#[test]
fn cgpa_before_after_reregistration_cutoff_and_summer() {
    let fixture = Fixture::new();

    // Standard CGPA before/after (also works when CGPA fell).
    fixture.shared(
        "grade_history.json",
        &grade_history(
            &[
                ("OLD1001", "4", "A", "Apr-2025"),
                ("OLD1002", "3", "B", "Apr-2025"),
                ("CSE1001", "4", "S", "Nov-2025"),
            ],
            "8.88",
            "11",
        ),
    );
    fixture.page("grades.json", &grades(&[("CSE1001", "S")]));
    let cgpa = fixture.report().cgpa.unwrap();
    assert!((cgpa.before.unwrap() - 60.0 / 7.0).abs() < 1e-9);
    assert_eq!(
        (cgpa.after, cgpa.credits_semester, cgpa.credits_total),
        (8.88, 4.0, 11.0)
    );

    // CGPA fell: before is still reported.
    fixture.shared(
        "grade_history.json",
        &grade_history(
            &[
                ("OLD1001", "4", "A", "Apr-2025"),
                ("CSE1001", "4", "B", "Nov-2025"),
            ],
            "8.5",
            "8",
        ),
    );
    fixture.page("grades.json", &grades(&[("CSE1001", "B")]));
    let fell = fixture.report().cgpa.unwrap();
    assert_eq!((fell.before, fell.after), (Some(9.0), 8.5));

    // Re-registered course keeps old F in `before` and latest grade in `after`,
    // while cutting off sessions after this semester.
    fixture.shared(
        "grade_history.json",
        &grade_history(
            &[
                ("MAT1001", "4", "F", "Apr-2025"),
                ("OLD1001", "4", "A", "Apr-2025"),
                ("MAT1001", "4", "B", "Nov-2025"),
                ("CSE1001", "4", "S", "Nov-2025"),
                ("NEW1001", "4", "E", "Apr-2026"),
            ],
            "8.2",
            "16",
        ),
    );
    fixture.page(
        "grades.json",
        &grades(&[("MAT1001", "B"), ("CSE1001", "S")]),
    );
    let cut = fixture.report().cgpa.unwrap();
    assert_eq!(
        (
            cut.before,
            cut.after,
            cut.credits_semester,
            cut.credits_total
        ),
        (Some(4.5), 9.0, 8.0, 12.0)
    );

    // Not in history yet (only an earlier attempt of a re-registered course) -> cgpa None.
    fixture.shared(
        "grade_history.json",
        &grade_history(
            &[
                ("OLD1001", "4", "B", "Apr-2025"),
                ("CSE1001", "4", "F", "Apr-2025"),
            ],
            "4",
            "4",
        ),
    );
    fixture.page("grades.json", &grades(&[("CSE1001", "S")]));
    let not_yet = fixture.report();
    assert_eq!(not_yet.cgpa, None);
    assert!(!not_yet.grades.unwrap().s_record);

    // First semester has no `before` (and still cuts off later semesters).
    fixture.shared(
        "grade_history.json",
        &grade_history(
            &[
                ("CSE1001", "4", "S", "Nov-2025"),
                ("MAT1001", "4", "A", "Nov-2025"),
                ("NEW1001", "4", "B", "Apr-2026"),
            ],
            "9",
            "12",
        ),
    );
    fixture.page(
        "grades.json",
        &grades(&[("CSE1001", "S"), ("MAT1001", "A")]),
    );
    let first = fixture.report().cgpa.unwrap();
    assert_eq!(
        (first.before, first.after, first.credits_total),
        (None, 9.5, 8.0)
    );

    // Summer semester matches its same-month session.
    let start = records::epoch_day("2026-06-02").unwrap();
    fixture.page(
        CALENDAR,
        &calendar(start..start + 25, &[(start + 27, "Final Assessment Test")]),
    );
    fixture.shared(
        "grade_history.json",
        &grade_history(
            &[
                ("OLD1001", "4", "B", "May-2026"),
                ("CSE1001", "4", "S", "Jun-2026"),
            ],
            "9",
            "8",
        ),
    );
    fixture.page("grades.json", &grades(&[("CSE1001", "S")]));
    let summer = fixture.report().cgpa.unwrap();
    assert_eq!((summer.before, summer.after), (Some(8.0), 9.0));
}

#[test]
fn degree_ranking_and_minimum_semesters() {
    let fixture = Fixture::new();

    // Only one graded semester -> no degree comparison yet, though cgpa exists.
    fixture.shared(
        "grade_history.json",
        &grade_history(&[("CSE1001", "4", "S", "Nov-2025")], "10", "4"),
    );
    fixture.page("grades.json", &grades(&[("CSE1001", "S")]));
    let one = fixture.report();
    assert!(one.degree.is_none() && one.cgpa.is_some());

    // Multiple semesters: ranks this semester and excludes later sessions.
    fixture.shared(
        "grade_history.json",
        &grade_history(
            &[
                ("X1001", "4", "S", "Nov-2024"),
                ("OLD1001", "4", "A", "Apr-2025"),
                ("OLD1002", "4", "B", "Apr-2025"),
                ("CSE1001", "4", "S", "Nov-2025"),
                ("MAT1001", "4", "A", "Nov-2025"),
                ("NEW1001", "4", "S", "Apr-2026"),
            ],
            "9.3",
            "24",
        ),
    );
    fixture.page(
        "grades.json",
        &grades(&[("CSE1001", "S"), ("MAT1001", "A")]),
    );
    let degree = fixture.report().degree.unwrap();
    let semesters: Vec<(&str, f64, bool)> = degree
        .semesters
        .iter()
        .map(|s| (s.short.as_str(), s.gpa, s.current))
        .collect();
    assert_eq!(
        semesters,
        [
            ("Nov '24", 10.0, false),
            ("Apr '25", 8.5, false),
            ("Nov '25", 9.5, true)
        ]
    );
    assert_eq!((degree.rank, degree.credits), (2, 20.0));
    assert_eq!(
        degree.by_distribution,
        [WrappedCredits {
            label: "Core".into(),
            credits: 20.0
        }]
    );
    assert!((degree.cgpa.unwrap() - 9.2).abs() < 1e-9);
}

#[test]
fn previous_semester_attendance_and_gpa_changes() {
    let fixture = Fixture::new();

    // Attendance improvement vs drop.
    fixture.page(
        ATTENDANCE,
        &attendance("AP2", vec![course("CSE1001", "ETH", 45, 50)]),
    );
    assert_eq!(fixture.report().previous, None);
    fixture.write(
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
    fixture.page(
        ATTENDANCE,
        &attendance("AP2", vec![course("CSE1001", "ETH", 35, 50)]),
    );
    assert_eq!(fixture.report().previous, None);

    // GPA improvement (including re-registered F in previous semester) vs drop.
    fixture.shared(
        "grade_history.json",
        &grade_history(
            &[
                ("OLD0001", "4", "S", "Nov-2024"),
                ("OLD1001", "4", "B", "Apr-2025"),
                ("OLD1002", "4", "A", "Apr-2025"),
                ("CSE1001", "4", "S", "Nov-2025"),
            ],
            "9",
            "16",
        ),
    );
    fixture.page("grades.json", &grades(&[("CSE1001", "S")]));
    assert_eq!(
        fixture.report().previous,
        Some(WrappedPrevious {
            semester_name: "Winter Semester 2024-25".into(),
            attendance_change: None,
            gpa_change: Some(1.5),
        })
    );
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
    fixture.shared(
        "grade_history.json",
        &grade_history(
            &[
                ("OLD1001", "4", "S", "Apr-2025"),
                ("OLD1002", "4", "A", "Apr-2025"),
                ("CSE1001", "4", "B", "Nov-2025"),
            ],
            "9",
            "12",
        ),
    );
    fixture.page("grades.json", &grades(&[("CSE1001", "B")]));
    assert_eq!(fixture.report().previous, None);

    // Sub-hundredth GPA change is suppressed.
    assert_eq!(previous("W".into(), None, Some((9.5, 9.497))), None);
    let delta = previous("W".into(), None, Some((9.5, 9.25)))
        .and_then(|p| p.gpa_change)
        .unwrap();
    assert!((delta - 0.25).abs() < 1e-9);
}

#[test]
fn outings_window_clipping_cutoff_and_biometric_override() {
    let fixture = Fixture::new();
    let (d, end) = (d0(), d0() + 70);

    // Status filter + window bounds.
    fixture.shared(
        "outing_general.json",
        &general_outing(vec![
            general(d - 1, d + 1, "Accepted", "Home"),
            general(d + 10, d + 11, "Waiting for approval", "Home"),
            general(d + 20, d + 22, "Accepted", "Vijayawada"),
        ]),
    );
    fixture.shared(
        "outing_weekend.json",
        &weekend_outing(vec![
            weekend(end, "Accepted", "Guntur"),
            weekend(end + 1, "Accepted", "Guntur"),
            weekend(d + 5, "Rejected", "Guntur"),
        ]),
    );
    let o = fixture.report().outings.unwrap();
    assert_eq!(
        (o.leaves, o.weekends, o.longest_leave_days, o.days_away),
        (1, 1, Some(3), 3)
    );

    // Days away clips to window end while longest_leave keeps full duration.
    fixture.shared("outing_weekend.json", &weekend_outing(vec![]));
    fixture.shared(
        "outing_general.json",
        &general_outing(vec![general(end - 1, end + 5, "Accepted", "Home")]),
    );
    let clip = fixture.report().outings.unwrap();
    assert_eq!(
        (
            clip.days_away,
            clip.longest_leave_days,
            clip.longest_stay_days,
            clip.top_place.as_deref()
        ),
        (2, Some(7), end - 1 - d, Some("Home"))
    );

    // Biometric punches override leave days; a cached day with 0 punches stays away.
    fixture.shared(
        "outing_general.json",
        &general_outing(vec![general(d + 10, d + 18, "Accepted", "Home")]),
    );
    let raw = fixture.report().outings.unwrap();
    assert_eq!(
        (raw.days_away, raw.longest_leave_days, raw.longest_stay_days),
        (9, Some(9), 70 - 18)
    );
    for day in [11, 12, 16, 17] {
        fixture.punches(d + day, &[("21:00:00", "MH2-FACE-IN-1")]);
    }
    fixture.punches(d + 14, &[]);
    let bio = fixture.report().outings.unwrap();
    assert_eq!(
        (
            bio.leaves,
            bio.days_away,
            bio.longest_leave_days,
            bio.longest_stay_days
        ),
        (1, 3, Some(3), 55)
    );

    // Future outings stop at yesterday; all-future returns None.
    let ahead = Fixture::new();
    let today = ahead.calendar_ending_after_today();
    ahead.shared(
        "outing_general.json",
        &general_outing(vec![general(today + 1, today + 3, "Accepted", "Home")]),
    );
    assert_eq!(ahead.report().outings, None);
    ahead.shared(
        "outing_general.json",
        &general_outing(vec![
            general(today - 10, today - 8, "Accepted", "Home"),
            general(today - 1, today + 6, "Accepted", "Vijayawada"),
            general(today + 5, today + 7, "Accepted", "Guntur"),
        ]),
    );
    ahead.shared(
        "outing_weekend.json",
        &weekend_outing(vec![
            weekend(today - 3, "Accepted", "Guntur"),
            weekend(today, "Accepted", "Guntur"),
            weekend(today + 2, "Accepted", "Guntur"),
        ]),
    );
    let cut = ahead.report().outings.unwrap();
    assert_eq!(
        (
            cut.leaves,
            cut.weekends,
            cut.days_away,
            cut.longest_leave_days,
            cut.longest_stay_days,
            cut.top_place.as_deref()
        ),
        (2, 1, 4, Some(3), 30, Some("Home"))
    );
}

#[test]
fn campus_missing_days_hostel_and_moves() {
    // Class punch venue parser.
    let read = |venue: &str| class_punch(venue).map(|p| (p.block, p.room, p.floor));
    assert_eq!(read("CB-214-FACE"), Some(("CB".into(), "214".into(), 2)));
    assert_eq!(read("AB1-G05-FACE"), Some(("AB1".into(), "G05".into(), 0)));
    assert_eq!(read("AB1-GF-(101)"), Some(("AB1".into(), "101".into(), 0)));
    assert_eq!(read("AB2-105-FACE").map(|p| p.2), Some(1));
    for venue in [
        "MH2-FACE-IN-7",
        "MH2-IN-3-(358)",
        "MH2-OUT-2-(342)",
        "AB1-FACE-OUT-1",
        "LIB-FACE",
        "Enrollment-Device-1",
        "",
    ] {
        assert_eq!(read(venue), None, "{venue}");
    }

    // Complete vs incomplete biometric cache (missing_days + campus earliest/latest).
    let fixture = Fixture::new();
    let d = d0();
    fixture.page(CALENDAR, &calendar(d..d + 3, &[]));
    fixture.punches(
        d,
        &[
            ("07:12:00", "MH2-FACE-OUT-1"),
            ("21:48:00", "MH2-FACE-IN-1"),
            ("08:00:00", "AB1-FACE-OUT-1"),
        ],
    );
    fixture.punches_at(
        d + 1,
        i64::from(d + 1) * 86_400 - 19_800 + 12 * 3600,
        &[("08:30:00", "MH2-FACE-IN-1"), ("16:00:00", "MH2-FACE-IN-1")],
    );
    assert_eq!(fixture.missing_days(), [d + 1, d + 2]);
    let campus = fixture.report().campus.unwrap();
    assert_eq!(
        (
            campus.days_cached,
            campus.days_total,
            campus.days_on_campus,
            campus.earliest_entry.as_deref(),
            campus.latest_return.as_deref()
        ),
        (1, 3, 1, Some("7:12 AM"), Some("9:48 PM"))
    );

    // Hosteller day starts at hostel OUT, counts out-time and naps.
    let hostel = Fixture::new();
    for day in [d, d + 1, d + 2, d + 3, d + 8] {
        let mut list = HOSTEL_DAY.to_vec();
        if day == d + 1 || day == d + 8 {
            list.push(("14:30:00", "CB-214-FACE"));
        }
        hostel.punches(day, &list);
    }
    let rep = hostel.report();
    assert_eq!(
        rep.campus.unwrap().earliest_entry.as_deref(),
        Some("6:27 AM")
    );
    let h = rep.hostel.unwrap();
    assert_eq!(
        (
            h.days,
            h.out_tenths,
            h.naps,
            h.nap_weekday,
            h.out_by_half_hour.len()
        ),
        (5, 41, 2, Some(1), 36)
    );
    assert!(h.out_by_half_hour[8] && h.out_by_half_hour[1]);
    assert!(!h.out_by_half_hour[0] && !h.out_by_half_hour[30]);

    // Hostel ignores IN before any OUT; day scholar gets hostel=None + moves=Some.
    let in_first = Fixture::new();
    for day in d..d + 5 {
        in_first.punches(
            day,
            &[
                ("07:00:00", "MH2-FACE-IN-4"),
                ("08:00:00", "MH2-FACE-OUT-3"),
                ("09:00:00", "MH2-FACE-IN-4"),
                ("09:30:00", "LIB-FACE"),
            ],
        );
    }
    let h2 = in_first.report().hostel.unwrap();
    assert_eq!((h2.days, h2.out_tenths, h2.naps), (5, 10, 0));

    let scholar = Fixture::new();
    for day in d..d + 5 {
        scholar.punches(
            day,
            &[("09:00:00", "CB-214-FACE"), ("11:00:00", "AB1-G05-FACE")],
        );
    }
    let srep = scholar.report();
    assert!(srep.hostel.is_none() && srep.moves.is_some());

    // Moves: counts floors, rooms, hops, cross-block climbs from ground, and needs >=5 days.
    let moves = Fixture::new();
    moves.punches(
        d,
        &[
            ("12:00:00", "AB1-G05-FACE"),
            ("09:00:00", "CB-214-FACE"),
            ("08:00:00", "MH2-FACE-OUT-3"),
            ("14:00:00", "AB1-301-FACE"),
            ("10:00:00", "CB-105-FACE"),
        ],
    );
    for day in d + 1..d + 4 {
        moves.punches(day, &[("09:00:00", "CB-214-FACE")]);
    }
    // 4 class-punch days + 1 hostel-only day -> under 5 days -> None.
    moves.punches(d + 4, &[("09:00:00", "MH2-FACE-IN-4")]);
    assert_eq!(moves.report().moves, None);

    moves.punches(d + 4, &[("09:00:00", "CB-214-FACE")]);
    let m = moves.report().moves.unwrap();
    assert_eq!(
        (m.floors, m.rooms, m.most_hops, m.most_hops_day),
        (13, 4, 1, d)
    );
    let blocks: Vec<(&str, i32)> = m
        .blocks
        .iter()
        .map(|b| (b.block.as_str(), b.rooms))
        .collect();
    assert_eq!(blocks, [("AB1", 2), ("CB", 2)]);

    // Moving to another block climbs from that block's ground floor (1 + 3 = 4, not 2).
    let cross = Fixture::new();
    cross.punches(
        d,
        &[("09:00:00", "CB-105-FACE"), ("10:00:00", "AB1-301-FACE")],
    );
    for day in d + 1..d + 5 {
        cross.punches(day, &[("09:00:00", "CB-G05-FACE")]);
    }
    assert_eq!(cross.report().moves.unwrap().floors, 4);
}

#[test]
fn on_duty_counts_tie_and_threshold() {
    let fixture = Fixture::new();
    fixture.page(
        ATTENDANCE,
        &attendance(
            "AP2",
            vec![
                course("CSE1001", "ETH", 13, 15),
                course("MAT1001", "ETH", 7, 8),
            ],
        ),
    );
    // 9 OD classes is under threshold.
    fixture.history(
        "CSE1001.theory",
        &runs(&[(9, "On Duty"), (3, "Present")], "A1"),
    );
    assert_eq!(fixture.report().on_duty, None);

    let classes = |od: i32, from: i32, present: i32, absent: i32| {
        let mut out = Vec::new();
        for (n, status) in [(od, "On Duty"), (present, "Present"), (absent, "Absent")] {
            for _ in 0..n {
                out.push((d0() + from + out.len() as i32, "08:00-08:50", status, "A1"));
            }
        }
        out
    };
    fixture.history("CSE1001.theory", &classes(8, 0, 5, 2));
    fixture.history("MAT1001.theory", &classes(4, 5, 3, 1));
    let od = fixture.report().on_duty.unwrap();
    assert_eq!((od.classes, od.days, od.present, od.absent), (12, 9, 8, 3));
    assert_eq!(
        od.top,
        [WrappedCourse {
            name: "CSE1001 name".into(),
            percent: 8
        }]
    );

    // Tie names both courses.
    fixture.history("MAT1001.theory", &classes(8, 5, 0, 0));
    let tied: Vec<(String, i32)> = fixture
        .report()
        .on_duty
        .unwrap()
        .top
        .into_iter()
        .map(|c| (c.name, c.percent))
        .collect();
    assert_eq!(
        tied,
        [("CSE1001 name".into(), 8), ("MAT1001 name".into(), 8)]
    );
}

#[test]
fn mosaic_and_arc_rules() {
    let fixture = Fixture::new();
    let d = d0();

    // Under 15 classes: neither mosaic nor arc.
    fixture.page(
        ATTENDANCE,
        &attendance("AP2", vec![course("CSE1001", "ETH", 14, 14)]),
    );
    fixture.history("CSE1001.theory", &runs(&[(14, "Present")], "A1"));
    let few = fixture.report();
    assert_eq!((few.mosaic, few.arc), (None, None));

    // Mosaic day classification, month ranking, and holiday/exam/outside cells.
    let mut cal = calendar(d..d + 60, &[(d + 70, "Final Assessment Test")]);
    cal["entries"].as_array_mut().unwrap().push(
        json!({"date": iso(d + 65), "kind": "Holiday", "group": "General (Semester)", "note": "Independence Day"}),
    );
    fixture.page(CALENDAR, &cal);
    let mut classes = vec![
        (d, "08:00-08:50", "Present", "A1"),
        (d + 1, "08:00-08:50", "Absent", "A1"),
        (d + 2, "08:00-08:50", "On Duty", "A1"),
        (d + 3, "08:00-08:50", "Present", "A1"),
        (d + 3, "09:00-09:50", "Absent", "A1"),
    ];
    classes.extend((7..21).map(|i| (d + i, "08:00-08:50", "Present", "A1")));
    classes.extend((28..41).map(|i| {
        let status = if i < 31 { "Absent" } else { "Present" };
        (d + i, "08:00-08:50", status, "A1")
    }));
    fixture.page(
        ATTENDANCE,
        &attendance("AP2", vec![course("CSE1001", "ETH", 27, 32)]),
    );
    fixture.history("CSE1001.theory", &classes);
    let m = fixture.report().mosaic.unwrap();
    assert_eq!((m.first_day, m.days.len(), m.class_days), (d, 77, 31));
    use WrappedDay::*;
    assert_eq!(
        (m.days[0], m.days[1], m.days[2], m.days[3], m.days[4]),
        (AllPresent, AllAbsent, OnDuty, Mixed, NoClass)
    );
    assert_eq!(
        (m.days[65], m.days[66], m.days[70], m.days[71]),
        (Holiday, NoClass, Exam, Outside)
    );
    let months: Vec<(i32, i32, Option<i32>)> = m
        .months
        .iter()
        .map(|m| (m.month, m.counted, m.percent))
        .collect();
    assert_eq!(months, [(7, 19, Some(90)), (8, 13, Some(77)), (9, 0, None)]);
    assert_eq!((m.months[0].first_day, m.months[2].last_day), (d, d + 70));
    assert_eq!((m.best_month, m.worst_month), (Some(0), Some(1)));

    // Worst month slump only triggers below 85%.
    let mut high: Vec<_> = (0..11)
        .map(|i| (d + i, "08:00-08:50", "Present", "A1"))
        .collect();
    high.extend((25..38).map(|i| {
        (
            d + i,
            "08:00-08:50",
            if i == 30 { "Absent" } else { "Present" },
            "A1",
        )
    }));
    fixture.page(
        ATTENDANCE,
        &attendance("AP2", vec![course("CSE1001", "ETH", 23, 24)]),
    );
    fixture.history("CSE1001.theory", &high);
    let high_m = fixture.report().mosaic.unwrap();
    assert_eq!((high_m.best_month, high_m.worst_month), (Some(0), None));

    // Arc with CAT phases + Comeback shape.
    fixture.page(
        CALENDAR,
        &calendar(
            (d..d + 60).filter(|&day| day != d + 15 && day != d + 30),
            &[
                (d + 15, "CAT - I"),
                (d + 30, "CAT - II"),
                (d + 70, "Final Assessment Test"),
            ],
        ),
    );
    fixture.page(
        ATTENDANCE,
        &attendance("AP2", vec![course("CSE1001", "ETH", 37, 45)]),
    );
    fixture.history(
        "CSE1001.theory",
        &runs(&[(15, "Present"), (8, "Absent"), (22, "Present")], "A1"),
    );
    let arc = fixture.report().arc.unwrap();
    let phases: Vec<(Option<&str>, Option<&str>, i32, bool)> = arc
        .phases
        .iter()
        .map(|p| (p.after.as_deref(), p.before.as_deref(), p.percent, p.lowest))
        .collect();
    assert_eq!(
        phases,
        [
            (None, Some("CAT-I"), 100, false),
            (Some("CAT-I"), Some("CAT-II"), 47, true),
            (Some("CAT-II"), None, 100, false),
        ]
    );
    let exams: Vec<(&str, i32, i32)> = arc
        .exams
        .iter()
        .map(|e| (e.name.as_str(), e.first_day, e.last_day))
        .collect();
    assert_eq!(
        exams,
        [
            ("CAT-I", d + 15, d + 15),
            ("CAT-II", d + 30, d + 30),
            ("FAT", d + 70, d + 70)
        ]
    );
    let drop = arc.drop.unwrap();
    assert_eq!(
        (
            arc.shape,
            arc.peak.day,
            arc.low.day,
            drop.from.day,
            drop.to.day,
            drop.from.shown_percent,
            drop.to.shown_percent
        ),
        (
            WrappedArcShape::Comeback,
            d + 9,
            d + 22,
            d + 9,
            d + 22,
            100,
            66
        )
    );
    assert!((drop.to.percent - 1500.0 / 23.0).abs() < 1e-9);
    assert!(arc.points.len() <= ARC_POINTS + 2);
    assert_eq!(
        (
            arc.points.first().map(|p| p.day),
            arc.points.last().map(|p| p.day)
        ),
        (Some(d + 9), Some(d + 44))
    );
    assert!(arc.points.iter().any(|p| p.day == d + 22));
    assert!(arc.points.windows(2).all(|w| w[0].day < w[1].day));

    // Arc without CATs has empty phases and Slide shape.
    let no_cats = Fixture::new();
    no_cats.page(
        ATTENDANCE,
        &attendance("AP2", vec![course("CSE1001", "ETH", 25, 30)]),
    );
    no_cats.history(
        "CSE1001.theory",
        &runs(&[(20, "Present"), (5, "Absent"), (5, "Present")], "A1"),
    );
    let slide = no_cats.report().arc.unwrap();
    assert!(slide.phases.is_empty());
    assert_eq!(
        (
            slide.shape,
            slide.low.shown_percent,
            slide.points.last().map(|p| p.shown_percent)
        ),
        (WrappedArcShape::Slide, 80, Some(84))
    );
}

#[test]
fn roi_total_marks_fallback_and_minimum_courses() {
    let fixture = Fixture::new();
    fixture.page(
        ATTENDANCE,
        &attendance(
            "AP2",
            vec![
                course("CSE1001", "ETH", 20, 25),
                course("CSE1001", "ELA", 10, 15),
                course("MAT1001", "ETH", 38, 40),
                course("PHY1001", "ETH", 36, 40),
            ],
        ),
    );
    fixture.page(
        "grades.json",
        &grades_with_totals(&[
            ("CSE1001", "88", "A"),
            ("MAT1001", "58", "C"),
            ("PHY1001", "80", "A"),
        ]),
    );
    let roi = fixture.report().roi.unwrap();
    let points: Vec<(&str, i32, i32)> = roi
        .points
        .iter()
        .map(|p| (p.course.as_str(), p.attendance, p.score))
        .collect();
    assert_eq!(
        points,
        [
            ("CSE1001 name", 75, 88),
            ("MAT1001 name", 95, 58),
            ("PHY1001 name", 90, 80)
        ]
    );
    assert_eq!(
        (roi.best, roi.grind, roi.source, roi.verdict),
        (
            0,
            Some(1),
            WrappedScoreSource::Total,
            WrappedRoiVerdict::BunkedAndAced
        )
    );

    // Falls back to marks when grades are absent; skips courses with <40% weightage; needs >=3.
    fixture.remove(&format!("{PAGES}/AP2/grades.json"));
    fixture.page(
        ATTENDANCE,
        &attendance(
            "AP2",
            vec![
                course("CSE1001", "ETH", 30, 40),
                course("MAT1001", "ETH", 36, 40),
                course("PHY1001", "ETH", 39, 40),
                course("ENG1001", "ETH", 39, 40),
            ],
        ),
    );
    fixture.page(
        "marks.json",
        &marks_page(&[
            ("CSE1001", &[("CAT1", "30"), ("CAT2", "30")]),
            ("MAT1001", &[("CAT1", "40"), ("CAT2", "40")]),
            ("PHY1001", &[("CAT1", "45"), ("CAT2", "45")]),
            ("ENG1001", &[("CAT1", "10")]),
        ]),
    );
    let mroi = fixture.report().roi.unwrap();
    let scores: Vec<(i32, i32)> = mroi
        .points
        .iter()
        .map(|p| (p.attendance, p.score))
        .collect();
    assert_eq!(scores, [(75, 60), (90, 80), (98, 90)]);
    assert_eq!(
        (mroi.source, mroi.verdict, mroi.best, mroi.grind),
        (
            WrappedScoreSource::Marks,
            WrappedRoiVerdict::ShowedUpPaidOff,
            2,
            Some(0)
        )
    );

    fixture.page(
        "marks.json",
        &marks_page(&[
            ("CSE1001", &[("CAT1", "30"), ("CAT2", "30")]),
            ("MAT1001", &[("CAT1", "40"), ("CAT2", "40")]),
        ]),
    );
    assert_eq!(fixture.report().roi, None);
}

#[test]
fn traps_count_missing_punch_absences() {
    let fixture = Fixture::new();
    let d = d0();
    fixture.page(
        ATTENDANCE,
        &attendance("AP2", vec![course("CSE1001", "ETH", 4, 9)]),
    );
    let classes = [
        (d, "08:00-08:50", "Absent", "A1"),
        (d + 1, "08:00-08:50", "Absent", "A1"),
        (d + 2, "08:00-08:50", "Absent", "A1"),
        (d + 3, "08:00-08:50", "Absent", "A1"),
        (d + 4, "08:00-08:50", "Absent", "A1"),
        (d + 7, "08:00-08:50", "Present", "A1"),
    ];
    let trapped = |plain: &[i32]| {
        let mut value = history(&classes);
        for record in value["records"].as_array_mut().unwrap() {
            let day = records::history_day(record["date"].as_str().unwrap()).unwrap();
            if record["status"] == "Absent" && !plain.contains(&day) {
                record["remark"] =
                    json!("No punch found during class hours between faculty punch.");
            }
        }
        value
    };
    fixture.page(
        &format!("{ATTENDANCE_DETAIL}/CSE1001.theory.json"),
        &trapped(&[d + 4]),
    );
    fixture.punches(d, &[("07:50:00", "CB-214-FACE")]);
    fixture.punches(d + 1, &[("10:00:00", "CB-214-FACE")]);
    let traps = fixture.report().traps.unwrap();
    assert_eq!(
        (traps.trapped, traps.absences, traps.checked, traps.punched),
        (4, 5, 2, 1)
    );
    assert_eq!(
        traps.by_course,
        [WrappedCourse {
            name: "CSE1001 name".into(),
            percent: 4
        }]
    );

    // Fewer than three trapped absences -> None.
    fixture.page(
        &format!("{ATTENDANCE_DETAIL}/CSE1001.theory.json"),
        &trapped(&[d + 2, d + 3, d + 4]),
    );
    assert_eq!(fixture.report().traps, None);
}

#[test]
fn ffcs_grades_week_and_hides_first_semester() {
    let make = |earlier: bool| {
        let fixture = Fixture::new();
        fixture.page(
            TIMETABLE,
            &timetable(&[
                (
                    "MON", "A1", "CSE1001", "Theory", "08:00", "08:50", "101", "CB ALL", "",
                ),
                (
                    "MON", "B1", "CSE1002", "Theory", "09:00", "09:50", "201", "AB1", "",
                ),
                (
                    "MON", "C1", "CSE1003", "Theory", "11:00", "11:50", "201", "AB1", "",
                ),
                (
                    "MON", "D2", "CSE1004", "Theory", "14:00", "14:50", "201", "AB1", "",
                ),
                (
                    "TUE", "L1+L2", "CSE1001", "Lab", "10:00", "11:40", "301", "CB", "",
                ),
                (
                    "TUE", "E1", "CSE1002", "Theory", "12:00", "12:50", "101", "CB", "",
                ),
            ]),
        );
        let month = if earlier { "Nov-2024" } else { "Nov-2025" };
        fixture.shared(
            "grade_history.json",
            &grade_history(&[("MAT1001", "4", "A", month)], "9", "4"),
        );
        fixture
    };

    let f = make(true).report().ffcs.unwrap();
    assert_eq!(
        (
            f.early,
            f.gap_minutes,
            f.lunch_free_days,
            f.class_days,
            f.score,
            f.grade,
            f.best,
            f.worst,
            f.sprints,
            f.sprint_from.as_deref(),
            f.sprint_to.as_deref(),
            f.week.len(),
        ),
        (
            1,
            130,
            1,
            2,
            76,
            WrappedGrade::A,
            WrappedFfcsPart::FreeDays,
            WrappedFfcsPart::Lunch,
            1,
            Some("CB"),
            Some("AB1"),
            6,
        )
    );
    assert_eq!(f.free_days, [2, 3, 4, 5]);
    assert!(f.week[4].lab && f.week[4].day == 1);

    // Hidden in first semester or without grade history.
    assert_eq!(make(false).report().ffcs, None);
    let no_hist = make(true);
    no_hist.remove(&format!("{PAGES}/grade_history.json"));
    assert_eq!(no_hist.report().ffcs, None);
}

#[test]
fn title_scoring_and_visibility_flags() {
    let both = WrappedReport {
        streak: Some(WrappedStreak {
            length: 45,
            total: 200,
            ..Default::default()
        }),
        attendance: Some(WrappedAttendance {
            percent: 95,
            ..Default::default()
        }),
        ..Default::default()
    };
    let topper = WrappedReport {
        grades: Some(WrappedGrades {
            gpa: 9.2,
            ..Default::default()
        }),
        ..Default::default()
    };
    let small_comeback = WrappedReport {
        comeback: Some(WrappedComeback {
            low_percent: 70,
            low_day: 0,
            final_percent: 80,
        }),
        ..both.clone()
    };
    let big_comeback = WrappedReport {
        comeback: Some(WrappedComeback {
            low_percent: 55,
            low_day: 0,
            final_percent: 90,
        }),
        ..both.clone()
    };
    let lab = WrappedReport {
        time: Some(WrappedTime {
            classes: 10,
            minutes: 1000,
            lab_minutes: 400,
            busiest_weekday: 0,
            ..Default::default()
        }),
        ..Default::default()
    };
    let streak = |length, total| WrappedReport {
        streak: Some(WrappedStreak {
            length,
            total,
            ..Default::default()
        }),
        ..Default::default()
    };

    for (report, show_grades, expected) in [
        (&both, true, WrappedTitle::IronStreak),
        (&topper, true, WrappedTitle::Topper),
        (&topper, false, WrappedTitle::SteadyCruiser),
        (&small_comeback, true, WrappedTitle::IronStreak),
        (&big_comeback, true, WrappedTitle::Comeback),
        (&lab, true, WrappedTitle::LabRat),
        // Iron streak scales relative to total classes with a 15-class minimum.
        (&streak(59, 336), true, WrappedTitle::IronStreak),
        (&streak(45, 400), true, WrappedTitle::SteadyCruiser),
        (&streak(14, 50), true, WrappedTitle::SteadyCruiser),
        (&streak(15, 100), true, WrappedTitle::IronStreak),
    ] {
        assert_eq!(t(report, show_grades), expected);
    }

    // Hostel-only titles skipped when show_hostel is false.
    let hosteller = WrappedReport {
        outings: Some(WrappedOutings {
            leaves: 6,
            weekends: 4,
            ..Default::default()
        }),
        attendance: Some(WrappedAttendance {
            percent: 91,
            ..Default::default()
        }),
        ..Default::default()
    };
    let earned = traits(&hosteller);
    assert_eq!(
        earned.iter().map(|t| t.title).collect::<Vec<_>>(),
        [
            WrappedTitle::Explorer,
            WrappedTitle::Regular,
            WrappedTitle::SteadyCruiser
        ]
    );
    assert_eq!(title(&earned, true, true), WrappedTitle::Explorer);
    assert_eq!(title(&earned, true, false), WrappedTitle::Regular);
}

fn rich_report() -> WrappedReport {
    WrappedReport {
        semester_id: "AP2026272".into(),
        semester_name: "Fall Semester 2026-27".into(),
        first_day: records::epoch_day("2026-07-14").unwrap(),
        last_day: records::epoch_day("2026-11-14").unwrap(),
        courses: 7,
        class_day_count: 72,
        habits: Some(WrappedHabits {
            early_percent: Some(64),
            early_classes: 20,
            ..Default::default()
        }),
        close_call: Some(WrappedCloseCall {
            course: "WATER AND SOCIETY".into(),
            spare: None,
            percent: 71,
            final_percent: 78,
            ..Default::default()
        }),
        time: Some(WrappedTime {
            minutes: 6000,
            lab_minutes: 2460,
            classes: 100,
            ..Default::default()
        }),
        hostel: Some(WrappedHostel {
            naps: 6,
            ..Default::default()
        }),
        crunch: Some(WrappedCrunch {
            papers: 5,
            most_in_a_day: 2,
            most_day: records::epoch_day("2026-11-21").unwrap(),
            first_day: records::epoch_day("2026-11-18").unwrap(),
            last_day: records::epoch_day("2026-11-24").unwrap(),
            ..Default::default()
        }),
        grades: Some(WrappedGrades {
            gpa: 9.3,
            s_count: 4,
            s_record: true,
            ..Default::default()
        }),
        traits: vec![
            WrappedTrait {
                title: WrappedTitle::Topper,
                score: 69,
                grades: true,
                hostel: false,
            },
            WrappedTrait {
                title: WrappedTitle::Regular,
                score: 45,
                grades: false,
                hostel: false,
            },
        ],
        ..Default::default()
    }
}

#[test]
fn mixtape_selection_visibility_determinism_and_edge_cases() {
    let report = rich_report();

    // Full hosteller: 5 unique tracks, duration sum matches total_secs.
    let with = mixtape(&report, "22BCE0001", true, true).unwrap();
    let numbers: Vec<i32> = with.tracks.iter().map(|t| t.number).collect();
    assert_eq!(numbers, [1, 2, 3, 4, 5]);
    let t = titles(&with);
    assert_eq!(
        (t[0], t[1], t[3], t[4]),
        (
            "8 AM Alarm (Snoozed Mix)",
            "Negotiating With 75%",
            "Double-Header Panic",
            "All-Time S-Grade Run"
        )
    );
    assert!(["Lab Rat Anthem", "Hostel Nap Interlude"].contains(&t[2]));
    assert_eq!(
        with.tracks.iter().map(|t| t.duration_secs).sum::<i32>(),
        with.total_secs
    );
    assert_eq!(
        (
            with.tracks[0].duration.as_str(),
            with.tracks[1].stat_line.as_str(),
            with.stamp.as_str(),
            with.genre.as_str(),
            with.no_skips
        ),
        (
            "6:04",
            "Water And Society · 71% → 78%",
            "FALL '26",
            "Honor-Roll Synth",
            false
        )
    );
    assert!(["Nine-Pointer Tape", "S-Grade Sessions"].contains(&with.album_title.as_str()));

    // Hiding grades swaps out Results tracks and grade metadata.
    let no_grades = mixtape(&report, "22BCE0001", false, true).unwrap();
    assert_ne!(with, no_grades);
    assert!(
        no_grades
            .tracks
            .iter()
            .all(|tr| tr.slot != WrappedTrackSlot::Results)
    );
    assert!(["Lab Rat Anthem", "Hostel Nap Interlude"].contains(&titles(&no_grades)[4]));
    assert_eq!(no_grades.genre, "75% Debar-Line Punk");
    assert!(["Clockwork Sem", "Daily Check-In EP"].contains(&no_grades.album_title.as_str()));

    // Hiding hostel omits hostel tracks and genre.
    let no_hostel = mixtape(&report, "22BCE0001", true, false).unwrap();
    assert!(!titles(&no_hostel).contains(&"Hostel Nap Interlude"));
    assert_ne!(no_hostel.genre, "Hostel-Nap Dream Pop");

    // Deterministic and tie-break scoped to near-ties only.
    let mut tie_report = report.clone();
    tie_report.habits = Some(WrappedHabits {
        early_percent: Some(64),
        early_classes: 20,
        worst_weekday: Some(4),
        worst_weekday_misses: 9,
        misses: 20,
        ..Default::default()
    });
    assert_eq!(
        mixtape(&tie_report, "22BCE0001", true, true),
        mixtape(&tie_report, "22BCE0001", true, true)
    );
    for regno in ["", "A", "22BCE0001", "23BCE7777", "24MIS0420", "zz"] {
        let tape = mixtape(&tie_report, regno, true, true).unwrap();
        assert_eq!(tape.tracks[1].title, "Negotiating With 75%", "{regno}");
        assert_eq!(
            tape.cover_seed,
            fnv1a(
                FNV_OFFSET_FOR_TESTS,
                format!("{regno}:AP2026272").as_bytes()
            )
        );
    }

    // Sparse day scholar without biometric or grades fills slots via borrowing.
    let sparse = WrappedReport {
        semester_name: "Fall Semester 2026-27".into(),
        first_day: records::epoch_day("2026-07-14").unwrap(),
        last_day: records::epoch_day("2026-11-14").unwrap(),
        courses: 6,
        class_day_count: 72,
        attendance: Some(WrappedAttendance {
            percent: 85,
            attended: 340,
            counted: 400,
            ..Default::default()
        }),
        habits: Some(WrappedHabits {
            early_percent: Some(64),
            early_classes: 20,
            worst_weekday: Some(0),
            worst_weekday_misses: 6,
            misses: 20,
            ..Default::default()
        }),
        time: Some(WrappedTime {
            minutes: 6000,
            lab_minutes: 600,
            classes: 110,
            ..Default::default()
        }),
        exams: Some(WrappedExams {
            cats: 6,
            fats: 5,
            top_venue: Some("AB1-208".into()),
            minutes: 1440,
        }),
        ..Default::default()
    };
    let sparse_tape = mixtape(&sparse, "", false, true).unwrap();
    assert_eq!(
        titles(&sparse_tape),
        [
            "8 AM Alarm (Snoozed Mix)",
            "Monday Vanishing Act",
            "Assigned Seat: AB1-208",
            "Under the Hall Clock",
            "FALL '26 Credits Roll",
        ]
    );
    assert_eq!(sparse_tape.tracks[3].stat_line, "24 h in exam halls");

    // Low attendance + CAT dip stay playful.
    let dip = WrappedReport {
        semester_name: "Winter Semester 2025-26".into(),
        first_day: records::epoch_day("2026-01-05").unwrap(),
        last_day: records::epoch_day("2026-04-30").unwrap(),
        courses: 6,
        class_day_count: 70,
        habits: Some(WrappedHabits {
            early_percent: Some(42),
            early_classes: 18,
            ..Default::default()
        }),
        close_call: Some(WrappedCloseCall {
            course: "Operating Systems".into(),
            spare: None,
            percent: 68,
            final_percent: 74,
            ..Default::default()
        }),
        marks: Some(WrappedMarks {
            cat_change: Some(-12),
            ..Default::default()
        }),
        ..Default::default()
    };
    let dip_tape = mixtape(&dip, "22BCE0001", true, true).unwrap();
    let dip_titles = titles(&dip_tape);
    assert_eq!(dip_titles.len(), 5);
    for expected in [
        "8 AM Alarm (Snoozed Mix)",
        "Negotiating With 75%",
        "Open-Book Plot Twist",
    ] {
        assert!(dip_titles.contains(&expected), "{dip_titles:?}");
    }
    assert_eq!(dip_tape.genre, "75% Debar-Line Punk");

    // Calendar-only report returns None.
    let empty = WrappedReport {
        semester_name: "Fall Semester 2026-27".into(),
        first_day: 100,
        last_day: 200,
        courses: 6,
        class_day_count: 72,
        holidays: 20,
        ..Default::default()
    };
    assert_eq!(mixtape(&empty, "", true, true), None);
}

#[test]
fn duration_encoders_short_names_and_guesses() {
    let valid = |secs: i32| {
        let text = clock_of(secs);
        let (m, s) = text.split_once(':').unwrap();
        assert!(s.len() == 2 && s.parse::<i32>().unwrap() < 60, "{text}");
        assert_eq!(
            m.parse::<i32>().unwrap() * 60 + s.parse::<i32>().unwrap(),
            secs
        );
    };
    for p in 0..=100 {
        valid(dur_pct(p));
    }
    for hundredths in 0..=1000 {
        valid(dur_gpa(f64::from(hundredths) / 100.0));
    }
    for n in [0, 1, 34, 59, 60, 420, 9999] {
        valid(dur_secs(n));
        valid(dur_pair(n, n));
    }
    for t in 0..=240 {
        valid(dur_pair(t / 10, (t % 10) * 6));
    }
    assert_eq!(
        (
            clock_of(dur_pct(64)),
            clock_of(dur_pct(100)),
            clock_of(dur_gpa(9.05)),
            clock_of(dur_pair(5, 7)),
            clock_of(dur_secs(137))
        ),
        (
            "6:04".into(),
            "10:00".into(),
            "9:03".into(),
            "5:07".into(),
            "2:17".into()
        )
    );
    assert_eq!(
        (
            dur_clock("7:05 AM"),
            dur_clock("12:00 PM"),
            dur_clock("11:59 PM"),
            dur_clock(""),
            minute_of("12:30 AM"),
            minute_of("9:48 PM")
        ),
        (
            Some(7 * 60 + 5),
            Some(12 * 60),
            Some(11 * 60 + 59),
            None,
            Some(30),
            Some(21 * 60 + 48)
        )
    );
    assert_eq!(
        span(
            records::epoch_day("2026-11-28").unwrap(),
            records::epoch_day("2026-12-04").unwrap()
        ),
        "28 Nov to 4 Dec"
    );

    // Short names and Unicode-safe truncation.
    assert_eq!(
        short_course("Cloud Computing and its Applications"),
        "Cloud Computing"
    );
    assert_eq!(short_course("INTRODUCTION TO PROGRAMMING"), "Programming");
    assert!(
        short_course("Systèmes Avancés de Réseaux Numériques")
            .chars()
            .count()
            <= 20
    );
    assert_eq!(fit("Ünïcødéwordwithoutspaces", 5).chars().count(), 5);
    assert_eq!(short_faculty("KANKANALA SRINIVAS - SENSE"), "Srinivas");
    assert_eq!(short_faculty("Ravi Kumar"), "Ravi Kumar");

    // Guess ranges always contain 4 options with exactly 1 exact answer (off == 0).
    let ranges = |p| {
        guesses(p)
            .into_iter()
            .map(|g| (g.from, g.to, g.off))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        ranges(86),
        [
            (80, Some(84), 2),
            (85, Some(89), 0),
            (90, Some(94), -4),
            (95, None, -9)
        ]
    );
    assert_eq!(
        ranges(87),
        [
            (75, Some(79), 8),
            (80, Some(84), 3),
            (85, Some(89), 0),
            (90, None, -3)
        ]
    );
    assert_eq!(
        (ranges(100)[3], ranges(100)[0], ranges(3)[0], ranges(61)[1]),
        (
            (95, None, 0),
            (80, Some(84), 16),
            (0, Some(4), 0),
            (55, Some(59), 2)
        )
    );
    for p in 0..=100 {
        let g = guesses(p);
        assert_eq!(
            (g.len(), g.iter().filter(|g| g.off == 0).count()),
            (4, 1),
            "{p}"
        );
    }
}
