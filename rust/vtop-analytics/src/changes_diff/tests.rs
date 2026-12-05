use serde::Serialize;
use vtop_proto::types::{
    AttendanceRecord, ClassKind as RawClassKind, ExamScheduleRecord, FullAttendanceRecord,
    GradeCourseRecord, MarksRecord, MarksRecordEach, PerExamScheduleRecord, TimetableSlot,
};

use super::*;

fn json(value: &impl Serialize) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn dt(page: &str, old: &[u8], new: &[u8]) -> Vec<Draft> {
    detect(page, old, new, &Context::default())
}

fn att(attended: &str, total: &str, percent: &str) -> AttendanceData {
    AttendanceData {
        records: vec![AttendanceRecord {
            serial: "1".into(),
            category: String::new(),
            course_name: "CSE4007 - Digital Image Processing".into(),
            course_code: "CSE4007".into(),
            course_type: "ETH".into(),
            faculty_detail: String::new(),
            classes_attended: attended.into(),
            total_classes: total.into(),
            attendance_percentage: percent.into(),
            attendence_fat_cat: String::new(),
            debar_status: String::new(),
            course_id: "AM_CSE4007".into(),
        }],
        semester_id: "S".into(),
        update_time: 0,
    }
}

#[test]
fn attendance_posted_is_verbatim() {
    let posted = dt(
        ATTENDANCE,
        &json(&att("30", "36", "84%")),
        &json(&att("31", "38", "82%")),
    );
    assert_eq!(posted.len(), 1);
    assert_eq!(posted[0].title, "Digital Image Processing (Theory)");
    assert_eq!(
        posted[0].body,
        "Attendance posted · 1 class present, 1 class absent, now 82%"
    );
    assert_eq!(posted[0].course_key.as_deref(), Some("CSE4007.theory"));
    assert!(!posted[0].urgent);

    let down = dt(
        ATTENDANCE,
        &json(&att("27", "36", "75%")),
        &json(&att("27", "37", "73%")),
    );
    assert_eq!(
        down[0].body,
        "Attendance below 75% · 1 class absent, now 73%"
    );
    assert!(down[0].urgent, "crossing below 75% is urgent");

    let mut lab_old = att("18", "20", "");
    lab_old.records[0].course_type = "ELA".into();
    let mut lab_new = att("20", "22", "");
    lab_new.records[0].course_type = "ELA".into();
    let lab = dt(ATTENDANCE, &json(&lab_old), &json(&lab_new));
    assert_eq!(lab[0].body, "Attendance posted · 2 classes present");
}

#[test]
fn debarred_is_its_own_change() {
    let mut debarred = att("20", "36", "56%");
    debarred.records[0].debar_status = "FAT : Debarred".into();
    let out = dt(ATTENDANCE, &json(&att("20", "36", "56%")), &json(&debarred));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].body, "Debarred · FAT : Debarred");
    assert!(out[0].urgent);
    let back = dt(ATTENDANCE, &json(&debarred), &json(&att("20", "36", "56%")));
    assert_eq!(back[0].body, "No longer debarred");
}

#[test]
fn unchanged_data_records_nothing() {
    let a = json(&att("30", "36", "84%"));
    assert!(dt(ATTENDANCE, &a, &a).is_empty());
    let t = json(&tt(vec![slot("MON", "08:00", "321")]));
    assert!(dt(TIMETABLE, &t, &t).is_empty());
    assert!(dt("unknown.json", &a, &a).is_empty());
}

#[test]
fn history_corrections() {
    let rec = |status: &str| FullAttendanceRecord {
        serial: "1".into(),
        date: "03-Nov-2026".into(),
        slot: "B2".into(),
        day_time: String::new(),
        status: status.into(),
        remark: String::new(),
    };
    let data = |status: &str| FullAttendanceData {
        records: vec![rec(status)],
        semester_id: "S".into(),
        update_time: 0,
        course_id: "AM_CSE4007".into(),
        course_type: "ETH".into(),
    };
    let page = format!("{ATTENDANCE_DETAIL}/CSE4007.theory.json");
    let fixed = dt(&page, &json(&data("Absent")), &json(&data("On Duty")));
    assert_eq!(fixed.len(), 1);
    assert_eq!(fixed[0].title, "CSE4007 (Theory)");
    assert_eq!(
        fixed[0].body,
        "Attendance corrected · 03-Nov-2026: absent → on duty"
    );
    let named = Context {
        names: [(
            "CSE4007".to_string(),
            "Digital Image Processing".to_string(),
        )]
        .into(),
        today: 0,
    };
    let fixed = detect(
        &page,
        &json(&data("Absent")),
        &json(&data("On Duty")),
        &named,
    );
    assert_eq!(fixed[0].title, "Digital Image Processing (Theory)");
    assert!(dt(&page, &json(&data("")), &json(&data("Present"))).is_empty());
}

fn marks_of(score: &str, titles: &[&str]) -> MarksData {
    MarksData {
        records: vec![MarksRecord {
            serial: "1".into(),
            coursecode: "CSE4007".into(),
            coursetitle: "Digital Image Processing".into(),
            coursetype: "ETH".into(),
            faculity: String::new(),
            slot: String::new(),
            marks: titles
                .iter()
                .enumerate()
                .map(|(i, t)| MarksRecordEach {
                    serial: format!("{}", i + 1),
                    markstitle: (*t).into(),
                    maxmarks: "50".into(),
                    weightage: String::new(),
                    status: String::new(),
                    scoredmark: score.into(),
                    weightagemark: String::new(),
                    remark: String::new(),
                })
                .collect(),
        }],
        semester_id: "S".into(),
        update_time: 0,
    }
}

#[test]
fn marks_published_and_updated() {
    let new = dt(
        MARKS,
        &json(&marks_of("40", &["CAT-1"])),
        &json(&marks_of("40", &["CAT-1", "CAT-2"])),
    );
    assert_eq!(new.len(), 1);
    assert_eq!(new[0].title, "Digital Image Processing");
    assert_eq!(new[0].body, "New marks · CAT-2 40/50");
    let filled = dt(
        MARKS,
        &json(&marks_of("", &["CAT-1"])),
        &json(&marks_of("41", &["CAT-1"])),
    );
    assert_eq!(filled[0].body, "New marks · CAT-1 41/50");
    let changed = dt(
        MARKS,
        &json(&marks_of("40", &["CAT-1"])),
        &json(&marks_of("42", &["CAT-1"])),
    );
    assert_eq!(changed[0].body, "Marks updated · CAT-1 40 → 42/50");
    let mut reweighed = marks_of("40", &["CAT-1"]);
    reweighed.records[0].marks[0].weightage = "15".into();
    let mut was = marks_of("40", &["CAT-1"]);
    was.records[0].marks[0].weightage = "10".into();
    let out = dt(MARKS, &json(&was), &json(&reweighed));
    assert_eq!(out[0].body, "Weightage changed · CAT-1 10 → 15");
    assert!(
        dt(
            MARKS,
            &json(&marks_of("40", &["CAT-1"])),
            &json(&marks_of("40.0", &["CAT-1"]))
        )
        .is_empty()
    );
    assert!(
        dt(
            MARKS,
            &json(&marks_of("", &["CAT-1"])),
            &json(&marks_of("", &["CAT-1", "CAT-2"]))
        )
        .is_empty()
    );
}

fn slot(day: &str, start: &str, room: &str) -> TimetableSlot {
    TimetableSlot {
        serial: String::new(),
        day: day.into(),
        slot: "A1".into(),
        course_code: "CSE4007".into(),
        course_type: "ETH".into(),
        room_no: room.into(),
        block: "CB".into(),
        start_time: start.into(),
        end_time: String::new(),
        name: "Digital Image Processing".into(),
        kind: RawClassKind::Theory,
        faculty: String::new(),
        credits: String::new(),
    }
}

fn tt(slots: Vec<TimetableSlot>) -> TimetableData {
    TimetableData {
        slots,
        courses: vec![],
        semester_id: "S".into(),
        update_time: 0,
    }
}

#[test]
fn timetable_moves_are_one_change_per_course() {
    let moved = dt(
        TIMETABLE,
        &json(&tt(vec![slot("MON", "08:00", "321")])),
        &json(&tt(vec![slot("MON", "08:00", "512")])),
    );
    assert_eq!(moved.len(), 1);
    assert_eq!(moved[0].title, "Digital Image Processing");
    assert_eq!(
        moved[0].body,
        "Timetable changed · MON 08:00 room CB 321 → CB 512"
    );
    let mut spaced = slot("MON", "08:00", " 321 ");
    spaced.block = "cb".into();
    assert!(
        dt(
            TIMETABLE,
            &json(&tt(vec![slot("MON", "08:00", "321")])),
            &json(&tt(vec![spaced]))
        )
        .is_empty()
    );
    let added = dt(
        TIMETABLE,
        &json(&tt(vec![slot("MON", "08:00", "321")])),
        &json(&tt(vec![
            slot("MON", "08:00", "321"),
            slot("TUE", "09:00", "321"),
        ])),
    );
    assert_eq!(added[0].body, "Timetable changed · + TUE 09:00 · CB 321");
}

fn exam(date: &str, venue: &str) -> ExamScheduleData {
    ExamScheduleData {
        exams: vec![PerExamScheduleRecord {
            records: vec![ExamScheduleRecord {
                serial: String::new(),
                slot: String::new(),
                course_name: "Digital Image Processing".into(),
                course_code: "CSE4007".into(),
                course_type: "ETH".into(),
                course_id: "AM_CSE4007".into(),
                exam_date: date.into(),
                exam_session: String::new(),
                reporting_time: String::new(),
                exam_time: "10:00".into(),
                venue: venue.into(),
                seat_location: String::new(),
                seat_no: String::new(),
            }],
            exam_type: "FAT".into(),
        }],
        semester_id: "S".into(),
        update_time: 0,
    }
}

#[test]
fn exams_added_changed_removed() {
    let empty = ExamScheduleData {
        exams: vec![],
        semester_id: "S".into(),
        update_time: 0,
    };
    let added = dt(EXAMS, &json(&empty), &json(&exam("16-Nov-2026", "")));
    assert_eq!(added[0].title, "Digital Image Processing");
    assert_eq!(added[0].body, "FAT scheduled · 16-Nov-2026 · 10:00");
    let unposted = dt(EXAMS, &json(&empty), &json(&exam("-", "-")));
    assert_eq!(unposted[0].body, "FAT scheduled · 10:00");
    let moved = dt(
        EXAMS,
        &json(&exam("16-Nov-2026", "")),
        &json(&exam("18-Nov-2026", "CB 101")),
    );
    assert_eq!(
        moved[0].body,
        "FAT updated · date 16-Nov-2026 → 18-Nov-2026, venue CB 101"
    );
    let posted = dt(
        EXAMS,
        &json(&exam("-", "")),
        &json(&exam("16-Nov-2026", "")),
    );
    assert_eq!(posted[0].body, "FAT updated · date 16-Nov-2026");
    assert!(
        dt(EXAMS, &json(&exam("16-Nov-2026", "")), &json(&empty)).is_empty(),
        "a blank schedule is VTOP failing, not every paper cancelled"
    );
    let both = with_paper(exam("16-Nov-2026", ""), "AM_CSE4010", "FAT");
    let removed = dt(EXAMS, &json(&both), &json(&exam("16-Nov-2026", "")));
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0].body, "FAT removed");
    assert_eq!(
        removed[0].delta,
        Some(ChangeDelta {
            before: Some("16 Nov · 10:00".into()),
            after: "Removed".into(),
            label: Some("FAT".into()),
            tone: ChangeTone::Danger,
        })
    );
}

/// `data` with another course's paper in `exam_type`'s group (a new group when none).
fn with_paper(mut data: ExamScheduleData, course_id: &str, exam_type: &str) -> ExamScheduleData {
    let mut paper = data.exams[0].records[0].clone();
    paper.course_id = course_id.into();
    paper.course_code = course_id.trim_start_matches("AM_").into();
    match data.exams.iter_mut().find(|g| g.exam_type == exam_type) {
        Some(group) => group.records.push(paper),
        None => data.exams.push(PerExamScheduleRecord {
            records: vec![paper],
            exam_type: exam_type.into(),
        }),
    }
    data
}

fn grade(g: &str) -> GradeViewData {
    GradeViewData {
        courses: vec![GradeCourseRecord {
            serial: String::new(),
            course_code: "CSE4007".into(),
            course_title: "Digital Image Processing".into(),
            course_type: "ETH".into(),
            grading_type: String::new(),
            grand_total: String::new(),
            grade: g.into(),
            course_id: "AM_CSE4007".into(),
        }],
        semesters: vec![],
        semester_id: "S".into(),
        update_time: 0,
    }
}

#[test]
fn grades_published_and_changed() {
    let out = dt(GRADES, &json(&grade("")), &json(&grade("A")));
    assert_eq!(
        (out[0].title.as_str(), out[0].body.as_str()),
        ("Digital Image Processing", "Grade published · A")
    );
    let out = dt(GRADES, &json(&grade("B")), &json(&grade("A")));
    assert_eq!(out[0].body, "Grade changed · B → A");
    assert!(dt(GRADES, &json(&grade("")), &json(&grade("F")))[0].urgent);
    assert!(dt(GRADES, &json(&grade("A")), &json(&grade("A"))).is_empty());
}

fn general(status: &str) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "student": null, "notice": "", "out_hours": [], "in_hours": [],
        "place_max_length": 0, "purpose_max_length": 0, "max_days_ahead": 0,
        "max_days_away": 0, "update_time": 0,
        "records": [{
            "serial": "7", "place": "Vijayawada", "purpose": "", "from_date": "2026-11-22",
            "from_time": "", "to_date": "", "to_time": "", "status": status, "pass_id": "",
        }],
    }))
    .unwrap()
}

#[test]
fn outings_decided() {
    let out = dt(GENERAL, &general("Pending"), &general("Accepted"));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].kind, ChangeKind::Outing);
    assert_eq!(out[0].title, "General outing");
    assert_eq!(out[0].body, "Accepted · Vijayawada, Sun 22 Nov");
    assert!(!out[0].urgent);
    assert!(dt(GENERAL, &general("Pending"), &general("Rejected"))[0].urgent);
    assert!(dt(GENERAL, &general("Pending"), &general("pending")).is_empty());
    let vacation = dt(VACATION, &general("Pending"), &general("Accepted"));
    assert_eq!(vacation[0].title, "Vacation request");
}

fn plan(paths: &[&str]) -> Vec<u8> {
    let lectures: Vec<_> = paths
        .iter()
        .map(|p| {
            serde_json::json!({
                "serial": "1", "date": "", "day": "", "topic": format!("Topic {p}"),
                "materials": [{ "label": "Download", "path": p }],
            })
        })
        .collect();
    serde_json::to_vec(&serde_json::json!({
        "semester_id": "S", "course_id": "AM_CSE4007", "all_materials_path": "",
        "general_materials_path": "", "syllabus_path": "", "has_course_plan": true,
        "update_time": 0, "lectures": lectures,
        "class": {
            "class_id": "C1", "erp_id": "", "class_group": "", "course_code": "CSE4007",
            "course_title": "Digital Image Processing", "course_type": "Embedded Theory",
            "slot": "", "faculty": "", "faculty_school": "",
        },
    }))
    .unwrap()
}

#[test]
fn new_course_files() {
    let page = format!("{PLANS}/C1.json");
    let out = dt(&page, &plan(&["a"]), &plan(&["a", "b", "c"]));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].title, "Digital Image Processing");
    assert_eq!(out[0].body, "2 new files · Topic b, Topic c");
    assert!(dt(&page, &plan(&["a", "b"]), &plan(&["a"])).is_empty());
}

fn cal(entries: &[(&str, &str, &str)]) -> Vec<u8> {
    let entries: Vec<_> = entries
        .iter()
        .map(|(date, kind, note)| {
            serde_json::json!({
                "date": date, "kind": kind, "group": "General (Semester)", "note": note,
            })
        })
        .collect();
    serde_json::to_vec(&serde_json::json!({
        "entries": entries, "semester_id": "S", "update_time": 0,
    }))
    .unwrap()
}

#[test]
fn calendar_days_from_today_on() {
    let context = Context {
        names: BTreeMap::new(),
        today: epoch_day("2026-11-21").unwrap(),
    };
    let old = cal(&[
        ("2026-11-10", "Instructional Day", ""),
        ("2026-11-22", "Instructional Day", ""),
    ]);
    let new = cal(&[
        ("2026-11-10", "Holiday", ""),
        ("2026-11-22", "Holiday", "Deepavali"),
    ]);
    let out = detect(CALENDAR, &old, &new, &context);
    assert_eq!(out.len(), 1, "a past day is no news");
    assert_eq!(out[0].title, "Academic calendar");
    assert_eq!(
        out[0].body,
        "Day changed · Sun 22 Nov: Instructional Day → Holiday (Deepavali)"
    );
    assert!(detect(CALENDAR, &new, &new, &context).is_empty());
}

#[test]
fn old_changes_read_subject_first() {
    let old = |title: &str, body: &str, key: Option<&str>| Change {
        id: "1".into(),
        kind: ChangeKind::Attendance,
        at_ms: 1,
        title: title.into(),
        body: body.into(),
        course_key: key.map(str::to_string),
        semester: Some("S".into()),
        urgent: false,
        delta: None,
    };
    let c = migrate(old(
        "Attendance below 75%",
        "Digital Image Processing (Theory): 1 class absent, now 74%",
        None,
    ));
    assert_eq!(c.title, "Digital Image Processing (Theory)");
    assert_eq!(c.body, "Attendance below 75% · 1 class absent, now 74%");
    assert!(c.urgent);
    let c = migrate(old(
        "Attendance corrected",
        "CSE4007 on 03-Nov-2026: absent → on duty",
        Some("CSE4007.lab"),
    ));
    assert_eq!(c.title, "CSE4007 (Lab)");
    assert_eq!(
        c.body,
        "Attendance corrected · 03-Nov-2026: absent → on duty"
    );
    let c = migrate(old(
        "Exam scheduled",
        "Digital Image Processing FAT: 16-Nov-2026 · 10:00",
        None,
    ));
    assert_eq!(c.title, "Digital Image Processing");
    assert_eq!(c.body, "FAT scheduled · 16-Nov-2026 · 10:00");
    let c = migrate(old("Exam removed", "Digital Image Processing FAT", None));
    assert_eq!(c.body, "FAT removed");
    let c = migrate(old(
        "New marks published",
        "Digital Image Processing: CAT-2 40/50",
        None,
    ));
    assert_eq!(c.body, "New marks · CAT-2 40/50");
    let legacy = migrate(old("Attendance below 75%", "now 74%", None));
    assert!(legacy.urgent);
    let new = old("General outing", "Accepted · Vijayawada, Sun 22 Nov", None);
    assert_eq!(migrate(new.clone()), new);
    let store = upgraded(ChangeStore {
        changes: vec![old(
            "Grade changed",
            "Digital Image Processing: B → A",
            None,
        )],
        ..ChangeStore::default()
    });
    assert_eq!(store.format, FORMAT);
    assert_eq!(store.changes[0].body, "Grade changed · B → A");
    assert_eq!(upgraded(store).changes[0].body, "Grade changed · B → A");
}

#[test]
fn store_primes_dedupes_and_trims() {
    let mut store = ChangeStore::default();
    assert!(!prime(&mut store, Some("S"), Some("S"), ATTENDANCE));
    assert!(prime(&mut store, Some("S"), Some("S"), ATTENDANCE));
    assert!(!prime(&mut store, Some("T"), Some("T"), ATTENDANCE));
    assert!(!prime(&mut store, Some("T"), None, GENERAL));
    assert!(store.primed.contains(&format!("-/{GENERAL}")));
    let d = |body: &str| draft(ChangeKind::Marks, "Course", body, "", None);
    assert_eq!(add(&mut store, vec![d("a")], Some("S"), 1_000), 1);
    assert_eq!(add(&mut store, vec![d("a"), d("b")], Some("S"), 2_000), 1);
    assert_eq!(store.changes[0].body, "b");
    for n in 0..200 {
        add(
            &mut store,
            vec![d(&format!("change {n}"))],
            Some("S"),
            10_000_000 + n,
        );
    }
    trim(&mut store, 4_000);
    assert!(serde_json::to_vec(&store).unwrap().len() <= 4_000);
    assert!(!store.changes.is_empty());
    assert_eq!(store.changes[0].body, "change 199", "the newest stays");
}

#[test]
fn change_semester_reads_and_writes_as_older_apps_did() {
    let change = |semester: Option<&str>| Change {
        id: "1-0".into(),
        kind: ChangeKind::Outing,
        at_ms: 1,
        title: "General outing".into(),
        body: "Approved".into(),
        course_key: None,
        semester: semester.map(str::to_string),
        urgent: false,
        delta: None,
    };
    let outing = r#"{"id":"1-0","kind":"Outing","at_ms":1,"title":"General outing","body":"Approved","course_key":null,"semester":"-","urgent":false}"#;
    assert_eq!(serde_json::to_string(&change(None)).unwrap(), outing);
    assert_eq!(
        serde_json::from_str::<Change>(outing).unwrap(),
        change(None)
    );
    let picked = outing.replace(r#""semester":"-""#, r#""semester":"S""#);
    assert_eq!(serde_json::to_string(&change(Some("S"))).unwrap(), picked);
    assert_eq!(
        serde_json::from_str::<Change>(&picked).unwrap(),
        change(Some("S"))
    );
    let empty = outing.replace(r#""semester":"-""#, r#""semester":"""#);
    assert_eq!(
        serde_json::from_str::<Change>(&empty).unwrap(),
        change(None)
    );
}

fn delta(before: Option<&str>, after: &str, label: Option<&str>, tone: ChangeTone) -> ChangeDelta {
    ChangeDelta {
        before: before.map(str::to_string),
        after: after.into(),
        label: label.map(str::to_string),
        tone,
    }
}

#[test]
fn attendance_deltas_follow_the_75_line() {
    // (old attended/total/percent, new, delta, urgent)
    let cases = [
        (
            ("30", "36", "84%"),
            ("31", "38", "82%"),
            delta(Some("84%"), "82%", None, ChangeTone::Warning),
            false,
        ),
        (
            ("30", "36", "82%"),
            ("32", "38", "84%"),
            delta(Some("82%"), "84%", None, ChangeTone::Positive),
            false,
        ),
        (
            ("28", "36", "78%"),
            ("28", "38", "73%"),
            delta(Some("78%"), "73%", Some("Below 75%"), ChangeTone::Danger),
            true,
        ),
        (
            ("26", "36", "72%"),
            ("26", "37", "70%"),
            delta(Some("72%"), "70%", Some("Below 75%"), ChangeTone::Danger),
            true,
        ),
        (
            ("26", "36", "72%"),
            ("27", "37", "73%"),
            delta(Some("72%"), "73%", Some("Below 75%"), ChangeTone::Warning),
            false,
        ),
        (
            ("26", "36", "72%"),
            ("29", "39", "75%"),
            delta(
                Some("72%"),
                "75%",
                Some("Back at 75%"),
                ChangeTone::Positive,
            ),
            false,
        ),
    ];
    for (old, new, want, urgent) in cases {
        let out = dt(
            ATTENDANCE,
            &json(&att(old.0, old.1, old.2)),
            &json(&att(new.0, new.1, new.2)),
        );
        assert_eq!(out.len(), 1, "{old:?} → {new:?}");
        assert_eq!(out[0].delta.as_ref(), Some(&want), "{old:?} → {new:?}");
        assert_eq!(out[0].urgent, urgent, "{old:?} → {new:?}");
    }
    let back = dt(
        ATTENDANCE,
        &json(&att("26", "36", "72%")),
        &json(&att("29", "39", "75%")),
    );
    assert_eq!(
        back[0].body,
        "Attendance back at 75% · 3 classes present, now 75%"
    );
    let first = dt(
        ATTENDANCE,
        &json(&att("0", "0", "0%")),
        &json(&att("0", "1", "0%")),
    );
    assert_eq!(first[0].delta.as_ref().unwrap().before, None);
    assert!(!first[0].urgent, "the first class has nothing to fall from");
}

#[test]
fn attendance_counts_only_new_classes_when_one_was_corrected() {
    // 1 class held, but 2 more attended: an old absence turned present as well.
    let out = dt(
        ATTENDANCE,
        &json(&att("30", "36", "83%")),
        &json(&att("32", "37", "86%")),
    );
    assert_eq!(out[0].body, "Attendance posted · 1 class present, now 86%");
}

#[test]
fn course_names_fill_in_from_context() {
    let mut nameless = att("30", "36", "84%");
    nameless.records[0].course_name = "CSE4007".into();
    let mut later = att("31", "37", "84%");
    later.records[0].course_name = "CSE4007".into();
    let context = Context {
        names: [("CSE4007".into(), "Digital  Image Processing".into())].into(),
        today: 0,
    };
    let out = detect(ATTENDANCE, &json(&nameless), &json(&later), &context);
    assert_eq!(out[0].title, "Digital Image Processing (Theory)");
}

#[test]
fn history_deltas_say_which_way() {
    let data = |status: &str| FullAttendanceData {
        records: vec![FullAttendanceRecord {
            serial: "1".into(),
            date: "03-Nov-2026".into(),
            slot: "B2".into(),
            day_time: String::new(),
            status: status.into(),
            remark: String::new(),
        }],
        semester_id: "S".into(),
        update_time: 0,
        course_id: "AM_CSE4007".into(),
        course_type: "ETH".into(),
    };
    let page = format!("{ATTENDANCE_DETAIL}/CSE4007.theory.json");
    let fixed = dt(&page, &json(&data("Absent")), &json(&data("Present")));
    assert_eq!(
        fixed[0].delta,
        Some(delta(Some("Absent"), "Present", None, ChangeTone::Positive))
    );
    assert!(!fixed[0].urgent);
    let marked = dt(&page, &json(&data("Present")), &json(&data("Absent")));
    assert_eq!(marked[0].delta.as_ref().unwrap().tone, ChangeTone::Danger);
    assert!(marked[0].urgent);
    assert!(
        dt(&page, &json(&data("present")), &json(&data(" Present "))).is_empty(),
        "case and spacing are no correction"
    );
}

#[test]
fn mark_deltas_and_noise() {
    let new = dt(
        MARKS,
        &json(&marks_of("40", &["CAT-1"])),
        &json(&marks_of("13.50", &["CAT-1", "CAT-2"])),
    );
    // CAT-1 moved from 40 to 13.5 too; only look at CAT-2 here.
    let cat2 = new
        .iter()
        .find(|d| d.body.starts_with("New marks"))
        .unwrap();
    assert_eq!(cat2.body, "New marks · CAT-2 13.5/50");
    assert_eq!(
        cat2.delta,
        Some(delta(None, "13.5/50", Some("CAT-2"), ChangeTone::Positive))
    );
    let up = dt(
        MARKS,
        &json(&marks_of("11", &["CAT-1"])),
        &json(&marks_of("13.5", &["CAT-1"])),
    );
    assert_eq!(
        up[0].delta,
        Some(delta(
            Some("11/50"),
            "13.5/50",
            Some("CAT-1"),
            ChangeTone::Positive
        ))
    );
    let down = dt(
        MARKS,
        &json(&marks_of("13.5", &["CAT-1"])),
        &json(&marks_of("11", &["CAT-1"])),
    );
    assert_eq!(down[0].delta.as_ref().unwrap().tone, ChangeTone::Warning);
    let absent = dt(
        MARKS,
        &json(&marks_of("", &["CAT-1"])),
        &json(&marks_of("AB", &["CAT-1"])),
    );
    assert_eq!(absent[0].delta.as_ref().unwrap().tone, ChangeTone::Danger);
    // "-" is VTOP's blank, and the same score in another format is no change.
    assert!(
        dt(
            MARKS,
            &json(&marks_of("", &["CAT-1"])),
            &json(&marks_of("-", &["CAT-1"]))
        )
        .is_empty()
    );
    assert!(
        dt(
            MARKS,
            &json(&marks_of("15", &["CAT-1"])),
            &json(&marks_of("15.00", &["CAT-1"]))
        )
        .is_empty()
    );
    // VTOP renumbering rows (a component added on top) moves no mark.
    let mut renumbered = marks_of("40", &["Quiz", "CAT-1"]);
    renumbered.records[0].marks[0].scoredmark = String::new();
    let mut spaced = marks_of("40", &["CAT-1"]);
    spaced.records[0].coursecode = " CSE4007 ".into();
    assert!(dt(MARKS, &json(&spaced), &json(&renumbered)).is_empty());
}

#[test]
fn timetable_blank_tables_lab_pairs_faculty_and_moves() {
    let one = json(&tt(vec![slot("MON", "08:00", "321")]));
    assert!(dt(TIMETABLE, &one, &json(&tt(vec![]))).is_empty());
    assert!(dt(TIMETABLE, &json(&tt(vec![])), &one).is_empty());

    let lab = |start: &str, slot_name: &str, room: &str| {
        let mut s = slot("TUE", start, room);
        s.slot = slot_name.into();
        s
    };
    let moved = dt(
        TIMETABLE,
        &json(&tt(vec![
            lab("14:00", "L39", "108"),
            lab("14:50", "L40", "108"),
        ])),
        &json(&tt(vec![
            lab("14:00", "L39", "214"),
            lab("14:50", "L40", "214"),
        ])),
    );
    assert_eq!(moved.len(), 1);
    assert_eq!(
        moved[0].body,
        "Timetable changed · TUE 14:00, TUE 14:50 room CB 108 → CB 214"
    );
    assert_eq!(
        moved[0].delta,
        Some(delta(
            Some("CB 108"),
            "CB 214",
            Some("TUE 14:00, TUE 14:50"),
            ChangeTone::Warning
        ))
    );

    let mut taught = slot("MON", "08:00", "321");
    taught.faculty = "Dr. A".into();
    let mut swapped = taught.clone();
    swapped.faculty = "Dr.  B".into();
    let faculty = dt(
        TIMETABLE,
        &json(&tt(vec![taught])),
        &json(&tt(vec![swapped])),
    );
    assert_eq!(faculty[0].body, "Timetable changed · faculty Dr. A → Dr. B");
    assert_eq!(
        faculty[0].delta,
        Some(delta(
            Some("Dr. A"),
            "Dr. B",
            Some("Faculty"),
            ChangeTone::Warning
        ))
    );

    let shifted = dt(
        TIMETABLE,
        &one,
        &json(&tt(vec![slot("WED", "10:00", "321")])),
    );
    assert_eq!(
        shifted[0].delta,
        Some(delta(
            Some("MON 08:00"),
            "WED 10:00",
            Some("Moved"),
            ChangeTone::Warning
        ))
    );
}

#[test]
fn exam_deltas_urgency_and_schedule_rotation() {
    let context = Context {
        names: BTreeMap::new(),
        today: history_day("14-Nov-2026").unwrap(),
    };
    let ex = |old: &ExamScheduleData, new: &ExamScheduleData| {
        detect(EXAMS, &json(old), &json(new), &context)
    };
    let empty = ExamScheduleData {
        exams: vec![],
        semester_id: "S".into(),
        update_time: 0,
    };
    let added = ex(&empty, &exam("19-Dec-2026", "AB-1 312"));
    assert_eq!(
        added[0].delta,
        Some(delta(
            None,
            "19 Dec · 10:00",
            Some("FAT"),
            ChangeTone::Neutral
        ))
    );
    let soon = ex(&exam("16-Nov-2026", ""), &exam("18-Nov-2026", ""));
    assert_eq!(
        soon[0].delta,
        Some(delta(
            Some("16 Nov · 10:00"),
            "18 Nov · 10:00",
            Some("FAT"),
            ChangeTone::Warning
        ))
    );
    assert!(soon[0].urgent, "moved within a week");
    let later = ex(&exam("16-Dec-2026", ""), &exam("18-Dec-2026", ""));
    assert!(!later[0].urgent);
    let venue = ex(&exam("16-Dec-2026", ""), &exam("16-Dec-2026", "AB-1 312"));
    assert_eq!(
        venue[0].delta,
        Some(delta(None, "AB-1 312", Some("FAT"), ChangeTone::Neutral))
    );
    assert!(
        ex(&exam("16-dec-2026", " "), &exam("16-Dec-2026", "-")).is_empty(),
        "case and blanks are no change"
    );

    // CAT-2 replacing CAT-1 on VTOP's page is no cancellation.
    let mut cat1 = exam("10-Nov-2026", "");
    cat1.exams[0].exam_type = "CAT1".into();
    let mut cat2 = exam("20-Nov-2026", "");
    cat2.exams[0].exam_type = "CAT2".into();
    let rotated = ex(&cat1, &cat2);
    assert_eq!(rotated.len(), 1);
    assert!(rotated[0].body.starts_with("CAT2 scheduled"));

    // A past paper leaving is done, not cancelled; an upcoming one dropped is urgent.
    let past = with_paper(exam("10-Nov-2026", ""), "AM_CSE4010", "FAT");
    assert!(ex(&past, &exam("10-Nov-2026", "")).is_empty());
    let mut upcoming = exam("16-Nov-2026", "");
    upcoming.exams[0].records[0].course_id = "AM_CSE4010".into();
    let dropped = ex(
        &with_paper(upcoming.clone(), "AM_CSE4007", "FAT"),
        &upcoming,
    );
    assert_eq!(dropped.len(), 1);
    assert!(dropped[0].urgent);
}

#[test]
fn grade_deltas() {
    let up = dt(GRADES, &json(&grade("B")), &json(&grade("A")));
    assert_eq!(
        up[0].delta,
        Some(delta(Some("B"), "A", None, ChangeTone::Positive))
    );
    let down = dt(GRADES, &json(&grade("A")), &json(&grade("C")));
    assert_eq!(down[0].delta.as_ref().unwrap().tone, ChangeTone::Warning);
    let failed = dt(GRADES, &json(&grade("")), &json(&grade("F")));
    assert_eq!(
        failed[0].delta,
        Some(delta(None, "F", None, ChangeTone::Danger))
    );
    assert!(dt(GRADES, &json(&grade("a")), &json(&grade(" A "))).is_empty());
    assert!(dt(GRADES, &json(&grade("A")), &json(&grade("-"))).is_empty());
}

#[test]
fn outing_and_file_deltas() {
    let accepted = dt(GENERAL, &general("Pending"), &general("Accepted"));
    assert_eq!(
        accepted[0].delta,
        Some(delta(
            Some("Pending"),
            "Accepted",
            None,
            ChangeTone::Positive
        ))
    );
    let rejected = dt(GENERAL, &general("Pending"), &general("Rejected"));
    assert_eq!(rejected[0].delta.as_ref().unwrap().tone, ChangeTone::Danger);
    assert!(dt(GENERAL, &general("Pending"), &general("")).is_empty());

    let page = format!("{PLANS}/C1.json");
    let two = dt(&page, &plan(&["a"]), &plan(&["a", "b", "c"]));
    assert_eq!(
        two[0].delta,
        Some(delta(None, "+2 files", None, ChangeTone::Positive))
    );
    let one = dt(&page, &plan(&["a"]), &plan(&["a", "b"]));
    assert_eq!(one[0].delta.as_ref().unwrap().after, "+1 file");
}

#[test]
fn calendar_deltas_and_blank_copy() {
    let context = Context {
        names: BTreeMap::new(),
        today: epoch_day("2026-11-21").unwrap(),
    };
    let old = cal(&[("2026-12-07", "Instructional Day", "")]);
    let holiday = cal(&[("2026-12-07", "Holiday", "")]);
    let out = detect(CALENDAR, &old, &holiday, &context);
    assert_eq!(
        out[0].delta,
        Some(delta(
            Some("Instructional Day"),
            "Holiday",
            Some("Mon 7 Dec"),
            ChangeTone::Positive
        ))
    );
    let back = detect(CALENDAR, &holiday, &old, &context);
    assert_eq!(back[0].delta.as_ref().unwrap().tone, ChangeTone::Warning);
    assert!(
        detect(CALENDAR, &old, &cal(&[]), &context).is_empty(),
        "a blank calendar is VTOP failing"
    );
    assert!(
        detect(
            CALENDAR,
            &old,
            &cal(&[("2026-12-07", "instructional  day", "")]),
            &context
        )
        .is_empty()
    );
}

#[test]
fn add_skips_spacing_repeats_and_keeps_each_step() {
    let mut store = ChangeStore::default();
    let step = |from: &str, to: &str| {
        draft(
            ChangeKind::Attendance,
            "Compiler Design (Theory)",
            "Attendance posted",
            &format!("now {to}"),
            Some("CSE3001.theory".into()),
        )
        .delta(Some(from.into()), to, None, ChangeTone::Warning)
    };
    assert_eq!(add(&mut store, vec![step("78%", "76%")], None, 1_000), 1);
    // The same again within one batch, and with odd spacing, is one change.
    let mut spaced = step("78%", "76%");
    spaced.title = "Compiler  Design (Theory) ".into();
    spaced.body = "Attendance  posted · now 76% ".into();
    assert_eq!(
        add(&mut store, vec![spaced, step("78%", "76%")], None, 2_000),
        0
    );
    let mut store = ChangeStore::default();
    assert_eq!(
        add(
            &mut store,
            vec![step("78%", "76%"), step("78%", "76%")],
            None,
            1_000
        ),
        1,
        "a batch repeating itself"
    );
    // The next step moments later is news of its own.
    assert_eq!(add(&mut store, vec![step("76%", "73%")], None, 3_000), 1);
    assert_eq!(store.changes.len(), 2);
    assert_eq!(store.changes[0].delta.as_ref().unwrap().after, "73%");
}

#[test]
fn changes_without_delta_read_as_before_and_delta_roundtrips() {
    // A changes.json entry written before deltas.
    let old = r#"{"id":"1-0","kind":"Marks","at_ms":1,"title":"CN","body":"New marks · CAT-2 13/15","course_key":null,"semester":"S"}"#;
    let change: Change = serde_json::from_str(old).unwrap();
    assert_eq!(change.delta, None);
    assert!(!change.urgent);
    let store: ChangeStore = serde_json::from_str(&format!(
        r#"{{"changes":[{old}],"seen_ms":0,"semester":"S","primed":[]}}"#
    ))
    .unwrap();
    assert_eq!(store.changes[0].delta, None);

    let with = Change {
        delta: Some(delta(
            Some("78%"),
            "73%",
            Some("Below 75%"),
            ChangeTone::Danger,
        )),
        ..change
    };
    let text = serde_json::to_string(&with).unwrap();
    assert!(
        text.contains(
            r#""delta":{"before":"78%","after":"73%","label":"Below 75%","tone":"Danger"}"#
        )
    );
    assert_eq!(serde_json::from_str::<Change>(&text).unwrap(), with);
}

fn marks_rows(rows: &[(&str, &str, &str)]) -> MarksData {
    MarksData {
        records: vec![MarksRecord {
            serial: "1".into(),
            coursecode: "CSE4007".into(),
            coursetitle: "Digital Image Processing".into(),
            coursetype: "ETH".into(),
            faculity: String::new(),
            slot: String::new(),
            marks: rows
                .iter()
                .enumerate()
                .map(|(i, (title, score, max))| MarksRecordEach {
                    serial: format!("{}", i + 1),
                    markstitle: (*title).into(),
                    maxmarks: (*max).into(),
                    weightage: String::new(),
                    status: String::new(),
                    scoredmark: (*score).into(),
                    weightagemark: String::new(),
                    remark: String::new(),
                })
                .collect(),
        }],
        semester_id: "S".into(),
        update_time: 0,
    }
}

#[test]
fn marks_insertions_reorders_and_duplicate_titles_never_cross_match() {
    // Q1 + Q2, then A3 inserted at the top or middle (shifting VTOP serials): only A3 is new.
    let before = marks_rows(&[("Q1", "8", "10"), ("Q2", "9", "10")]);
    let inserted_top = marks_rows(&[("A3", "14", "15"), ("Q1", "8", "10"), ("Q2", "9", "10")]);
    let out = dt(MARKS, &json(&before), &json(&inserted_top));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].body, "New marks · A3 14/15");

    let inserted_mid = marks_rows(&[("Q1", "8", "10"), ("A3", "14", "15"), ("Q2", "9", "10")]);
    let out = dt(MARKS, &json(&before), &json(&inserted_mid));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].body, "New marks · A3 14/15");

    // Going from 1 "Quiz" to 2 "Quiz" rows must not re-fire the first Quiz.
    let one_quiz = marks_rows(&[("Quiz", "8", "10")]);
    let two_quizzes = marks_rows(&[("Quiz", "8", "10"), ("Quiz", "9", "10")]);
    let out = dt(MARKS, &json(&one_quiz), &json(&two_quizzes));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].body, "New marks · Quiz 9/10");

    // Inserting A3 before two duplicate "Quiz" rows (shifting serials 1,2 -> 2,3) only fires A3.
    let shifted_dups = marks_rows(&[("A3", "14", "15"), ("Quiz", "8", "10"), ("Quiz", "9", "10")]);
    let out = dt(MARKS, &json(&two_quizzes), &json(&shifted_dups));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].body, "New marks · A3 14/15");

    // Reordering duplicate-title rows is not a change.
    let reordered = marks_rows(&[("Quiz", "9", "10"), ("Quiz", "8", "10")]);
    assert!(dt(MARKS, &json(&two_quizzes), &json(&reordered)).is_empty());

    // Updating one of two duplicate-title rows reports only that update.
    let updated_dup = marks_rows(&[("Quiz", "8", "10"), ("Quiz", "10", "10")]);
    let out = dt(MARKS, &json(&two_quizzes), &json(&updated_dup));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].body, "Marks updated · Quiz 9 → 10/10");
}

#[test]
fn outings_ignore_row_serial_shifts_when_new_request_prepended() {
    let old = serde_json::to_vec(&serde_json::json!({
        "student": null, "notice": "", "out_hours": [], "in_hours": [],
        "place_max_length": 0, "purpose_max_length": 0, "max_days_ahead": 0,
        "max_days_away": 0, "update_time": 0,
        "records": [{
            "serial": "1", "place": "Home", "purpose": "Break", "from_date": "2026-11-10",
            "from_time": "09:00 AM", "to_date": "2026-11-12", "to_time": "06:00 PM",
            "status": "Leave Request Accepted", "pass_id": "L100", "cancel_id": "",
        }],
    }))
    .unwrap();
    // Student applies for a new outing: VTOP prepends it at S.No 1 and shifts Home to S.No 2.
    let prepended = serde_json::to_vec(&serde_json::json!({
        "student": null, "notice": "", "out_hours": [], "in_hours": [],
        "place_max_length": 0, "purpose_max_length": 0, "max_days_ahead": 0,
        "max_days_away": 0, "update_time": 0,
        "records": [
            {
                "serial": "1", "place": "Guntur", "purpose": "Errand", "from_date": "2026-11-22",
                "from_time": "10:00 AM", "to_date": "2026-11-22", "to_time": "05:00 PM",
                "status": "Waiting for Warden's Approval", "pass_id": "", "cancel_id": "L200",
            },
            {
                "serial": "2", "place": "Home", "purpose": "Break", "from_date": "2026-11-10",
                "from_time": "09:00 AM", "to_date": "2026-11-12", "to_time": "06:00 PM",
                "status": "Leave Request Accepted", "pass_id": "L100", "cancel_id": "",
            },
        ],
    }))
    .unwrap();
    assert!(
        dt(GENERAL, &old, &prepended).is_empty(),
        "prepending a new outing must not cross-match statuses by S.No"
    );

    // Later the Guntur request is approved (cancel_id moves to pass_id) and another is prepended.
    let approved = serde_json::to_vec(&serde_json::json!({
        "student": null, "notice": "", "out_hours": [], "in_hours": [],
        "place_max_length": 0, "purpose_max_length": 0, "max_days_ahead": 0,
        "max_days_away": 0, "update_time": 0,
        "records": [
            {
                "serial": "1", "place": "Vijayawada", "purpose": "Visit", "from_date": "2026-11-28",
                "from_time": "10:00 AM", "to_date": "2026-11-28", "to_time": "05:00 PM",
                "status": "Waiting for Warden's Approval", "pass_id": "", "cancel_id": "L300",
            },
            {
                "serial": "2", "place": "Guntur", "purpose": "Errand", "from_date": "2026-11-22",
                "from_time": "10:00 AM", "to_date": "2026-11-22", "to_time": "05:00 PM",
                "status": "Leave Request Accepted", "pass_id": "L200", "cancel_id": "",
            },
            {
                "serial": "3", "place": "Home", "purpose": "Break", "from_date": "2026-11-10",
                "from_time": "09:00 AM", "to_date": "2026-11-12", "to_time": "06:00 PM",
                "status": "Leave Request Accepted", "pass_id": "L100", "cancel_id": "",
            },
        ],
    }))
    .unwrap();
    let out = dt(GENERAL, &prepended, &approved);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].body, "Leave Request Accepted · Guntur, Sun 22 Nov");
}

#[test]
fn outing_mentor_to_warden_transition_is_neutral_and_declined_is_danger() {
    let warden = dt(
        GENERAL,
        &general("Waiting for Mentor's Approval"),
        &general("Waiting for Warden's Approval"),
    );
    assert_eq!(warden.len(), 1);
    assert_eq!(
        warden[0].delta.as_ref().unwrap().tone,
        ChangeTone::Neutral,
        "Waiting for Warden's Approval is still pending, not approved"
    );
    assert!(!warden[0].urgent);

    let declined = dt(
        GENERAL,
        &general("Waiting for Warden's Approval"),
        &general("Leave Request Declined"),
    );
    assert_eq!(declined.len(), 1);
    assert_eq!(declined[0].delta.as_ref().unwrap().tone, ChangeTone::Danger);
    assert!(declined[0].urgent);

    let approved = dt(
        GENERAL,
        &general("Waiting for Warden's Approval"),
        &general("Approved by Warden"),
    );
    assert_eq!(approved.len(), 1);
    assert_eq!(
        approved[0].delta.as_ref().unwrap().tone,
        ChangeTone::Positive
    );
    assert!(!approved[0].urgent);
}
