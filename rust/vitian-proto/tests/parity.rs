//! One student's data from VTOP's parsers and from VITian: no semester is mixed into another, and
//! switching between the two sources reports no change.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use vitian_proto::wire::{
    AllDayTimetableResponse, AttendanceCalculatorResponse, AttendanceViewResponse, MarksResponse,
    ProctorDetailResponse, ProctorMessageResponse, RegisteredCoursesResponse, SemesterListResponse,
    VitianAttendanceMeta,
};
use vitian_proto::{
    fill_marks_faculty, map_attendance, map_exam_schedule, map_full_attendance, map_marks,
    map_mentor, map_semesters, map_timetable,
};
use vtop_analytics::changes_diff::{Context, detect};
use vtop_proto::spec;
use vtop_proto::types::{
    AttendanceData, ClassKind, ExamScheduleData, FullAttendanceData, MarksData, MentorData,
    TimetableData,
};

const FALL: &str = "AP2026272";
const WINTER: &str = "AP2026275";

fn read<T: DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).expect("fixture")
}

/// What the inbox would say if `new` replaced `old`.
fn changes(page: &str, old: &impl Serialize, new: &impl Serialize) -> Vec<String> {
    let json = |data: &dyn Fn() -> serde_json::Result<Vec<u8>>| data().expect("page");
    detect(
        page,
        &json(&|| serde_json::to_vec(old)),
        &json(&|| serde_json::to_vec(new)),
        &Context::default(),
    )
    .into_iter()
    .map(|d| d.body)
    .collect()
}

/// Switching to VITian and back says nothing.
fn assert_quiet(page: &str, vtop: &impl Serialize, vitian: &impl Serialize) {
    assert_eq!(changes(page, vtop, vitian), [""; 0], "VTOP to VITian");
    assert_eq!(changes(page, vitian, vtop), [""; 0], "VITian to VTOP");
}

/// The same page but for when it was fetched.
fn assert_same(vtop: &impl Serialize, vitian: &impl Serialize) {
    let value = |v: &dyn Fn() -> serde_json::Result<Value>| v().expect("page");
    assert_eq!(
        value(&|| serde_json::to_value(vtop)),
        value(&|| serde_json::to_value(vitian))
    );
}

fn registered() -> RegisteredCoursesResponse {
    let course = |sem: &str, class: &str, code: &str, title: &str, kind: &str, room: &str, emp| {
        json!({"semesterSubId": sem, "classId": format!("{sem}{class}"), "courseCode": code,
               "courseTitle": title, "courseType": kind, "roomNumber": room, "empName": emp,
               "erpId": "70001", "slotName": "x"})
    };
    read(json!({"coursePage": [
        // Not in VTOP's order.
        course(FALL, "001482", "SWE2009", "Analysis of Algorithms", "ELA", "CB - 321", "VIKRAM NAIR"),
        course(FALL, "000055", "CSE4007", "Digital Image Processing", "ETH", "CB - 315", "ASHA K RAO"),
        course(FALL, "001497", "SWE3004", "Front End Design", "ELA", "CB - 121", "Meera Pillai"),
        course(FALL, "000820", "SWE4004", "Cloud Computing", "EPJ", "NIL", "Ravi Teja"),
        course(FALL, "001564", "LIB2019", "Water and Society", "TH", "CB - 214", "Sana Iqbal"),
        course(WINTER, "000055", "ECE3001", "Embedded Systems", "TH", "AB1 - 101", "Someone Else"),
    ]}))
}

fn vtop_attendance() -> AttendanceData {
    read(json!({"semester_id": FALL, "update_time": 1, "records": [
        {"serial": "1", "category": "General (Semester)",
         "course_name": "CSE4007 - Digital Image Processing - Embedded Theory",
         "course_code": "AP2026272000055 - B2+TB2 - 315", "course_type": "ETH",
         "faculty_detail": "Asha K Rao - SENSE", "classes_attended": "24", "total_classes": "39",
         "attendance_percentage": "62%", "attendence_fat_cat": "-",
         "debar_status": "CAT - II : Debarred & Permitted", "course_id": "AM_CSE4007_00100"},
        {"serial": "2", "category": "General (Semester)",
         "course_name": "SWE2009 - Analysis of Algorithms - Embedded Lab",
         "course_code": "AP2026272001482 - L7+L8 - 321", "course_type": "ELA",
         "faculty_detail": "Vikram Nair - SCOPE", "classes_attended": "28", "total_classes": "30",
         "attendance_percentage": "94%", "attendence_fat_cat": "-", "debar_status": "-",
         "course_id": "AM_SWE2009_00100"},
    ]}))
}

/// Both semesters in one list, as VITian answers between them.
fn vitian_attendance() -> AttendanceViewResponse {
    let course = |sem: &str,
                  class: &str,
                  code: &str,
                  title: &str,
                  kind: &str,
                  slot: &str,
                  n: [i32; 3]| {
        json!({"semesterSubId": sem, "classGroupId": "ALL03", "courseId": format!("AM_{code}_00100"),
               "courseCode": code, "courseTitle": title, "courseType": kind,
               "classId": format!("{sem}{class}"), "slotName": slot, "attendanceSlot": slot,
               "patternId": 11, "totalStudentUnits": n[0], "totalUnits": n[1],
               "attendancePercentage": n[2], "remainingUnits": 0, "numberOfUnits": 1})
    };
    read(json!({"viewAttendanceCal": [
        course(FALL, "001482", "SWE2009", "Analysis of Algorithms", "ELA", "L7+L8", [28, 30, 94]),
        course(WINTER, "000055", "ECE3001", "Embedded Systems", "TH", "A1+TA1", [1, 1, 100]),
        course(FALL, "000055", "CSE4007", "Digital Image Processing", "ETH", "B2+TB2", [24, 39, 62]),
    ]}))
}

#[test]
fn attendance() {
    let vtop = vtop_attendance();
    let resp = vitian_attendance();
    let (page, metas) = map_attendance(&resp, &registered(), FALL, Some(&vtop), 1).expect("fall");
    assert_same(&vtop, &page);
    assert_quiet(spec::ATTENDANCE.file, &vtop, &page);
    assert_eq!(metas.len(), 2);
    assert!(metas.contains(&VitianAttendanceMeta {
        course_id: "AM_CSE4007_00100".into(),
        course_type: "ETH".into(),
        semester_sub_id: FALL.into(),
        class_id: "AP2026272000055".into(),
        attendance_slot: "B2+TB2".into(),
        pattern_id: 11,
        class_group_id: "ALL03".into(),
    }));

    // Only the other semester's row, with nothing taken from this one's page.
    let (winter, _) = map_attendance(&resp, &registered(), WINTER, Some(&vtop), 1).expect("winter");
    assert_eq!(winter.semester_id, WINTER);
    let [course] = &winter.records[..] else {
        panic!("{winter:?}")
    };
    assert_eq!(
        course.course_name,
        "ECE3001 - Embedded Systems - Theory Only"
    );
    assert_eq!(course.course_code, "AP2026275000055 - A1+TA1 - 101");
    assert_eq!(course.faculty_detail, "Someone Else");
    for none in ["AP2025264", ""] {
        assert!(map_attendance(&resp, &registered(), none, Some(&vtop), 1).is_none());
    }

    // The check above can fail: a class more is news.
    let mut more = page;
    more.records[1].total_classes = "32".into();
    assert_eq!(changes(spec::ATTENDANCE.file, &vtop, &more).len(), 1);
}

/// Without the registered courses the rooms and faculty stay as saved.
#[test]
fn attendance_without_registered_courses() {
    let vtop = vtop_attendance();
    let none = read(json!({"coursePage": null}));
    let (page, _) =
        map_attendance(&vitian_attendance(), &none, FALL, Some(&vtop), 1).expect("fall");
    assert_same(&vtop, &page);
}

#[test]
fn full_attendance() {
    let vtop: FullAttendanceData = read(json!({
        "semester_id": FALL, "update_time": 1, "course_id": "AM_CSE4007_00100", "course_type": "ETH",
        "records": [
            {"serial": "1", "date": "10-11-2026", "slot": "B2", "day_time": "TUE / 16:00-16:50",
             "status": "Present", "remark": ""},
            {"serial": "2", "date": "06-11-2026", "slot": "TB2", "day_time": "FRI / 15:00-15:50",
             "status": "Absent", "remark": "Late"},
            {"serial": "3", "date": "04-11-2026", "slot": "L11+L12", "day_time": "WED / 11:40-13:10",
             "status": "On Duty", "remark": ""},
        ]
    }));
    let class = |date: &str, day: &str, slot: &str, time: &str, code: &str, status: Value| {
        json!({"attendanceDate": date, "attendanceDay": day, "attendanceSlot": slot, "classUnit": 1,
               "classTime": time, "attendanceStatus": code, "attendanceStatusDescription": status})
    };
    let resp: AttendanceCalculatorResponse = read(json!({"attendanceDetail": [
        class("10-11-2026", "TUE", "B2", "04:00 PM - 04:50 PM", "P", json!("Present")),
        class("06-11-2026", "Friday", "TB2", "03:00 PM - 03:50 PM", "A", json!(null)),
        class("04-11-2026", "wed", "L11+L12", "11:40 AM - 01:10 PM", "O", json!("On Duty")),
    ]}));
    let page = map_full_attendance(&resp, FALL, "AM_CSE4007_00100", "ETH", Some(&vtop), 1)
        .expect("classes");
    assert_same(&vtop, &page);
    let file = format!("{}/CSE4007.theory.json", spec::FULL_ATTENDANCE.file);
    assert_quiet(&file, &vtop, &page);

    let mut corrected = page;
    corrected.records[1].status = "On Duty".into();
    assert_eq!(changes(&file, &vtop, &corrected).len(), 1);
    let empty = read(json!({"attendanceDetail": null}));
    assert!(map_full_attendance(&empty, FALL, "AM_CSE4007_00100", "ETH", None, 1).is_none());
}

fn vtop_timetable() -> TimetableData {
    let slot = |serial: &str,
                day: &str,
                label: &str,
                [code, kind, name]: [&str; 3],
                room: &str,
                start: &str,
                end: &str,
                faculty: &str| {
        let lab = kind == "ELA";
        json!({"serial": serial, "day": day, "slot": label, "course_code": code,
               "course_type": kind, "room_no": room, "block": "CB ALL", "start_time": start,
               "end_time": end, "name": name, "kind": if lab { "Lab" } else { "Theory" },
               "faculty": faculty, "credits": if lab { "1.0" } else { "3.0" }})
    };
    let image = ["CSE4007", "ETH", "Digital Image Processing"];
    let water = ["LIB2019", "TH", "Water and Society"];
    let algorithms = ["SWE2009", "ELA", "Analysis of Algorithms"];
    let front_end = ["SWE3004", "ELA", "Front End Design"];
    let course = |code: &str, name: &str, kind: &str, credits: &str| json!({"course_code": code, "name": name, "course_type": kind, "credits": credits});
    read(json!({"semester_id": FALL, "update_time": 1, "slots": [
        // VTOP starts some morning classes at :01.
        slot("7", "TUE", "G1", water, "214", "11:01", "11:51", "Sana Iqbal - VISH"),
        slot("16", "TUE", "B2", image, "315", "16:00", "16:50", "Asha K Rao - SENSE"),
        slot("18", "WED", "B2", image, "315", "17:00", "17:50", "Asha K Rao - SENSE"),
        slot("1", "WED", "L7", algorithms, "321", "08:00", "08:50", "Vikram Nair - SCOPE"),
        slot("2", "WED", "L8", algorithms, "321", "08:50", "09:40", "Vikram Nair - SCOPE"),
        // Not two equal halves.
        slot("8", "WED", "L11", front_end, "121", "11:40", "12:30", "Meera Pillai - SCOPE"),
        slot("10", "WED", "L12", front_end, "121", "12:30", "13:10", "Meera Pillai - SCOPE"),
        slot("14", "FRI", "TB2", image, "315", "15:00", "15:50", "Asha K Rao - SENSE"),
    ], "courses": [
        course("CSE4007", "Digital Image Processing", "Embedded Theory", "3.0"),
        course("LIB2019", "Water and Society", "Theory Only", "3.0"),
        course("SWE2009", "Analysis of Algorithms", "Embedded Lab", "1.0"),
        course("SWE3004", "Front End Design", "Embedded Lab", "1.0"),
        course("SWE4004", "Cloud Computing", "Embedded Project", "1.0"),
    ]}))
}

/// Labs in one row, no course codes, the course's whole slot and a blocked room.
fn vitian_timetable() -> Value {
    let class =
        |class: &str, title: &str, kind: &str, slot: &str, room: &str, start: &str, end: &str| {
            json!({"semesterSubId": FALL, "classId": format!("{FALL}{class}"), "courseCode": null,
               "courseTitle": title, "courseType": kind, "slotName": slot, "roomNumber": room,
               "classStartTime": start, "classEndTime": end, "classSlot": null})
        };
    let image = |start: &str, end: &str| {
        class(
            "000055",
            "Digital Image Processing",
            "ETH",
            "B2+TB2",
            "CB - 315",
            start,
            end,
        )
    };
    json!({"currentDay": "MON", "timeTable": {
        "FRI": [image("03:00 PM", "03:50 PM")],
        "TUE": [
            image("04:00 PM", "04:50 PM"),
            class("001564", "Water and Society", "TH", "G1+TG1", "CB - 214", "11:00 AM", "11:50 AM"),
        ],
        "WED": [
            class("001482", "Analysis of Algorithms", "ELA", "L7+L8", "CB - 321", "08:00 AM", "09:40 AM"),
            class("001497", "Front End Design", "ELA", "L11+L12", "CB - 121", "11:40 AM", "01:10 PM"),
            image("05:00 PM", "05:50 PM"),
        ],
    }})
}

#[test]
fn timetable() {
    let vtop = vtop_timetable();
    let resp: AllDayTimetableResponse = read(vitian_timetable());
    let page = map_timetable(&resp, &registered(), FALL, Some(&vtop), 1).expect("fall");
    // Labs in their two periods, VTOP's times and labels, and the project without a class.
    assert_same(&vtop, &page);
    assert_quiet(spec::TIMETABLE.file, &vtop, &page);
    // Saved from VITian and refreshed from it again.
    let again = map_timetable(&resp, &registered(), FALL, Some(&page), 1).expect("fall");
    assert_same(&page, &again);

    for none in [WINTER, "AP2025264", ""] {
        assert!(map_timetable(&resp, &registered(), none, Some(&vtop), 1).is_none());
    }

    // VTOP parses "AB-2-ALL" as block "AB 2"; VITian's "AB2 - 114" / "AB-2 - 114" must keep it
    // quiet instead of appending the "2" a second time ("AB2 2").
    let mut ab_space_vtop = vtop.clone();
    ab_space_vtop.slots[0].block = "AB 2".into();
    ab_space_vtop.slots[0].room_no = "114".into();
    for vitian_room in ["AB2 - 114", "AB-2 - 114", "AB 2 - 114"] {
        let mut vitian = vitian_timetable();
        vitian["timeTable"]["TUE"][1]["roomNumber"] = json!(vitian_room);
        let mapped = map_timetable(&read(vitian), &registered(), FALL, Some(&ab_space_vtop), 1)
            .expect("fall");
        assert_same(&ab_space_vtop, &mapped);
        assert_quiet(spec::TIMETABLE.file, &ab_space_vtop, &mapped);
    }
}

#[test]
fn timetable_reports_real_changes_once() {
    let vtop = vtop_timetable();
    let map = |resp: Value| map_timetable(&read(resp), &registered(), FALL, Some(&vtop), 1);

    let mut moved = vitian_timetable();
    moved["timeTable"]["FRI"][0]["roomNumber"] = json!("AB1 - 210");
    let page = map(moved).expect("fall");
    assert_eq!(
        changes(spec::TIMETABLE.file, &vtop, &page),
        ["Timetable changed · FRI 15:00 room CB ALL 315 → AB1 ALL 210"]
    );

    let mut later = vitian_timetable();
    later["timeTable"]["FRI"][0]["classStartTime"] = json!("04:00 PM");
    later["timeTable"]["FRI"][0]["classEndTime"] = json!("04:50 PM");
    let page = map(later).expect("fall");
    assert_eq!(changes(spec::TIMETABLE.file, &vtop, &page).len(), 1);
    let friday = page.slots.iter().find(|s| s.day == "FRI").expect("friday");
    assert_eq!((&*friday.start_time, &*friday.credits), ("16:00", "3.0"));
    assert_eq!(friday.faculty, "Asha K Rao - SENSE");
}

/// A class that cannot be placed would read as removed, so VTOP is asked instead.
#[test]
fn timetable_is_whole_or_none() {
    let vtop = vtop_timetable();
    let none = read(json!({"coursePage": []}));
    let resp = read(vitian_timetable());
    assert!(map_timetable(&resp, &none, FALL, Some(&vtop), 1).is_none());

    let mut untimed = vitian_timetable();
    untimed["timeTable"]["FRI"][0]["classStartTime"] = json!(null);
    assert!(map_timetable(&read(untimed), &registered(), FALL, Some(&vtop), 1).is_none());
}

#[test]
fn timetable_without_a_saved_page() {
    let page =
        map_timetable(&read(vitian_timetable()), &registered(), FALL, None, 1).expect("fall");
    assert_eq!(page.slots.len(), 8);
    assert_eq!(page.courses.len(), 5);
    let lab: Vec<_> = page
        .slots
        .iter()
        .filter(|s| s.course_code == "SWE2009")
        .map(|s| (&*s.slot, &*s.start_time, &*s.end_time, s.kind))
        .collect();
    assert_eq!(
        lab,
        [
            ("L7", "08:00", "08:50", ClassKind::Lab),
            ("L8", "08:50", "09:40", ClassKind::Lab)
        ]
    );
    assert_eq!(
        (&*page.slots[0].block, &*page.slots[0].room_no),
        ("CB", "214")
    );
}

fn vtop_marks() -> MarksData {
    let mark = |serial: &str,
                title: &str,
                max: &str,
                weight: &str,
                status: &str,
                scored: &str,
                got: &str| {
        json!({"serial": serial, "markstitle": title, "maxmarks": max, "weightage": weight,
               "status": status, "scoredmark": scored, "weightagemark": got, "remark": ""})
    };
    read(json!({"semester_id": FALL, "update_time": 1, "records": [
        {"serial": "1", "coursecode": "CSE4007", "coursetitle": "Digital Image Processing",
         "coursetype": "Embedded Lab", "faculity": "Abdul Kareem", "slot": "L25+L26", "marks": [
            mark("1", "Exp2", "10", "10", "Absent", "0.0", "0"),
            mark("2", "Exp10", "10", "10", "Present", "9.0", "9"),
        ]},
        {"serial": "2", "coursecode": "CSE4007", "coursetitle": "Digital Image Processing",
         "coursetype": "Embedded Theory", "faculity": "Asha K Rao", "slot": "B2+TB2", "marks": [
            mark("1", "CAT1", "50", "15", "Present", "35.5", "10.65"),
            mark("2", "QUIZ", "20", "10", "Present", "16.0", "8"),
            mark("3", "QUIZ", "20", "10", "Present", "19.0", "9.5"),
        ]},
    ]}))
}

fn vitian_marks() -> MarksResponse {
    let mark = |title: &str,
                max: &str,
                weight: i32,
                status: &str,
                scored: Value,
                got: f64,
                remark: &str| {
        json!({"markTitle": title, "maxMark": max, "weightagePercent": weight, "studentStatus": status,
               "marksGiven": scored, "weightageMarkView": got, "remark": remark})
    };
    let course = |kind: &str, slot: &str, marks: Value| {
        json!({"semesterSubId": FALL, "courseCode": "CSE4007", "courseTitle": "Digital Image Processing",
               "courseType": kind, "slotName": slot, "studentMarkList": marks})
    };
    read(
        json!({"expireFlag": null, "result": "1", "Fall Semester 2026-27": [
            course("ETH", "B2+TB2", json!([
                mark("QUIZ", "20", 10, "P", json!(19), 9.5, "19"),
                mark("CAT1", "50", 15, "P", json!(35.5), 10.65, "35.5"),
                mark("QUIZ", "20", 10, "P", json!(16.0), 8.0, "16"),
            ])),
            course("ELA", "L25+L26", json!([
                mark("Exp10", "10", 10, "P", json!(9), 9.0, "9.0"),
                mark("Exp2", "10", 10, "A", json!(0), 0.0, "0"),
            ])),
        ]}),
    )
}

#[test]
fn marks() {
    let (vtop, resp) = (vtop_marks(), vitian_marks());
    let page = map_marks(&resp, FALL, Some(&vtop), 1).expect("fall");
    assert_same(&vtop, &page);
    assert_quiet(spec::MARKS.file, &vtop, &page);

    // VITian's marks stay on the last semester after the next has begun.
    for none in [WINTER, ""] {
        assert!(map_marks(&resp, none, Some(&vtop), 1).is_none());
    }

    let mut raised = page;
    raised.records[1].marks[0].scoredmark = "40.0".into();
    assert_eq!(changes(spec::MARKS.file, &vtop, &raised).len(), 1);
}

#[test]
fn marks_without_a_saved_page_name_the_faculty() {
    let mut page = map_marks(&vitian_marks(), FALL, None, 1).expect("fall");
    fill_marks_faculty(&mut page, &registered());
    let faculty: Vec<_> = page.records.iter().map(|r| &*r.faculity).collect();
    // The lab is not among the registered courses.
    assert_eq!(faculty, ["ASHA K RAO", ""]);
}

#[test]
fn a_real_remark_is_kept() {
    let resp: MarksResponse = read(json!({"Fall": [{
        "semesterSubId": FALL, "courseCode": "C", "courseTitle": "T", "courseType": "TH", "slotName": "A1",
        "studentMarkList": [{"markTitle": "Quiz", "marksGiven": 9, "maxMark": "10",
            "weightagePercent": 10, "weightageMarkView": 9, "studentStatus": "P", "remark": "Good"}]
    }]}));
    let page = map_marks(&resp, FALL, None, 1).expect("fall");
    assert_eq!(page.records[0].marks[0].remark, "Good");
}

#[test]
fn exams() {
    let paper = |serial: &str,
                 [code, class, slot]: [&str; 3],
                 date: &str,
                 venue: &str,
                 place: &str,
                 seat: &str| {
        json!({"serial": serial, "slot": slot, "course_name": "Course", "course_code": code,
               "course_type": "ETH", "course_id": format!("{FALL}{class}"), "exam_date": date,
               "exam_session": "FN1", "reporting_time": "09:30 AM",
               "exam_time": "10:00 AM - 01:00 PM", "venue": venue, "seat_location": place,
               "seat_no": seat})
    };
    let (a, b) = (
        ["SWE2009", "000875", "A2+TA2"],
        ["CSE4007", "000055", "B2+TB2"],
    );
    let vtop: ExamScheduleData = read(json!({"semester_id": FALL, "update_time": 1, "exams": [
        {"exam_type": "FAT", "records": [
            paper("1", a, "17-Nov-2026", "CB-504", "R1C6", "30"),
            paper("2", b, "19-Nov-2026", "-", "-", "-"),
        ]},
        {"exam_type": "CAT1", "records": [paper("1", a, "17-Aug-2026", "CB-423", "R6C6", "40")]},
    ]}));
    let row = |sem: &str, [code, class, slot]: [&str; 3], date: &str, venue: Value, seat: &str| {
        json!({"courseCode": code, "courseTitle": "Course", "courseType": "ETH",
               "classId": format!("{sem}{class}"), "slot": slot, "examDate": date,
               "examSession": "FN1", "examTime": "10:00 AM - 01:00 PM", "venue": venue,
               "seatNo": seat})
    };
    let fall = json!({
        "FAT": [
            row(FALL, a, "17-Nov-2026", json!("CB-504"), "30/R1C6/09:30 AM"),
            row(FALL, b, "19-Nov-2026", json!(null), "-/-/09:30 AM"),
        ],
        "CAT1": [row(FALL, a, "17-Aug-2026", json!("CB-423"), "40/R6C6/09:30 AM")],
    });
    let page = map_exam_schedule(&read(fall.clone()), FALL, None, 1).expect("fall");
    assert_quiet(spec::EXAM_SCHEDULE.file, &vtop, &page);
    // This test's JSON keys are sorted, so compare exam by exam.
    for exam in &vtop.exams {
        let same = page.exams.iter().find(|e| e.exam_type == exam.exam_type);
        assert_same(&Some(exam), &same);
    }
    for none in [WINTER, ""] {
        assert!(map_exam_schedule(&read(fall.clone()), none, None, 1).is_none());
    }

    // No seat yet, so no reporting time either: the saved one stays until the paper moves.
    let mut unseated = fall.clone();
    unseated["FAT"][1]["seatNo"] = json!(null);
    let reporting = |resp: &Value| {
        let page = map_exam_schedule(&read(resp.clone()), FALL, Some(&vtop), 1).expect("fall");
        let fat = page.exams.into_iter().find(|e| e.exam_type == "FAT");
        fat.expect("fat").records[1].reporting_time.clone()
    };
    assert_eq!(reporting(&unseated), "09:30 AM");
    unseated["FAT"][1]["examDate"] = json!("20-Nov-2026");
    assert_eq!(reporting(&unseated), "-");

    // Another semester's papers, and an exam with only those, are left out.
    let mut mixed = fall;
    mixed["FAT"].as_array_mut().expect("papers").insert(
        0,
        row(WINTER, b, "01-May-2027", json!("X"), "1/R1C1/09:30 AM"),
    );
    mixed["CAT2"] = json!([row(WINTER, a, "01-Mar-2027", json!("X"), "1/R1C1/09:30 AM")]);
    assert_same(
        &page,
        &map_exam_schedule(&read(mixed.clone()), FALL, None, 1).expect("fall"),
    );
    let winter = map_exam_schedule(&read(mixed), WINTER, None, 1).expect("winter");
    assert_eq!(winter.exams.len(), 2);

    let mut moved = page;
    moved.exams[0].records[0].venue = "CB-101".into();
    assert_eq!(changes(spec::EXAM_SCHEDULE.file, &vtop, &moved).len(), 1);
}

#[test]
fn semesters() {
    let resp: SemesterListResponse = read(json!({"semesterList": [
        {"semesterSubId": WINTER, "semesterDescription": "Winter Semester 2026-27",
         "semesterDescriptionShort": "WIN", "statusDescription": "Open"},
        {"semesterSubId": FALL, "semesterDescription": "Fall Semester 2026-27",
         "semesterDescriptionShort": "FALL", "statusDescription": "Closed"},
    ]}));
    let page = map_semesters(&resp, 1).expect("semesters");
    let pairs: Vec<_> = page.semesters.iter().map(|s| (&*s.id, &*s.name)).collect();
    assert_eq!(
        pairs,
        [
            (WINTER, "Winter Semester 2026-27"),
            (FALL, "Fall Semester 2026-27")
        ]
    );
    assert!(map_semesters(&read(json!({})), 1).is_none());
}

#[test]
fn mentor() {
    let vtop: MentorData = read(json!({"update_time": 1, "messages": [], "details": [
        {"label": "Faculty ID", "value": "10001"},
        {"label": "Faculty Name", "value": "Faculty Name"},
        {"label": "Faculty Designation", "value": "Assistant Professor"},
        {"label": "School", "value": "School of Advanced Sciences"},
        {"label": "Cabin", "value": "AB1-101"},
        {"label": "Faculty Department", "value": "Department of Mathematics"},
        {"label": "Faculty Email", "value": "mentor@vitap.ac.in"},
        {"label": "Faculty intercom", "value": ""},
        {"label": "Faculty Mobile Number", "value": "9000000000"},
    ]}));
    let detail = |id: i32| -> ProctorDetailResponse {
        read(
            json!({"employeeId": id, "firstName": "Faculty Name", "designation": "Assistant Professor",
            "school": "School of Advanced Sciences", "cabin": "AB1-101", "empImage": "AAAA",
            "vitEmailId": "mentor@vitap.ac.in", "mobileNumber": 9000000000_i64}),
        )
    };
    let quiet = ProctorMessageResponse::default();
    let page = map_mentor(&detail(10001), &quiet, Some(&vtop), 1).expect("mentor");
    assert_same(&vtop, &page);
    // A new mentor keeps nothing of the last one.
    let new = map_mentor(&detail(10002), &quiet, Some(&vtop), 1).expect("mentor");
    assert_eq!(new.details.len(), 7);

    let messages = read(json!({"proctorMessage": [
        {"employeeId": "10001", "message": "Meet me\n at noon", "postedDate": "27-Oct-2026",
         "expiryDate": null, "firstName": "Faculty Name"}]}));
    let page = map_mentor(&detail(10001), &messages, None, 1).expect("mentor");
    let fields: Vec<_> = page.messages[0]
        .fields
        .iter()
        .map(|f| (&*f.label, &*f.value))
        .collect();
    assert_eq!(
        fields,
        [
            ("Message", "Meet me at noon"),
            ("From", "Faculty Name"),
            ("Posted on", "27-Oct-2026")
        ]
    );
}
