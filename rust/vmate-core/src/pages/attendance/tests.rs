use futures_lite::future::block_on;
use serde_json::json;
use vmate_domain::policy::od_marks::OdMark;
use vtop_analytics::records::ClassStatus;

use super::*;
use crate::PAGES;
use crate::runtime::ManualClock;
use crate::test_vtop::{SEMESTER, signed_in};

fn mark(course_key: &str, class: &AttendedClass) -> OdMark {
    OdMark {
        course_key: course_key.into(),
        day: class.day,
        slot: class.slot.clone(),
        start: class.start,
    }
}

#[test]
fn fetching_a_history_clears_the_marks_it_posts() {
    let clock = ManualClock::at(1_782_000_000_000);
    let (core, _vtop) = signed_in("od-posted", &clock);
    let key = "CSE2001.theory";
    let detail = block_on(core.fetch_attendance_detail("f".into(), key.into())).unwrap();
    core.settings.set(SettingChange::OdMarked {
        on: true,
        marks: detail.classes.iter().map(|c| mark(key, c)).collect(),
    });
    assert_eq!(core.settings().od_marks.len(), 3);

    block_on(core.fetch_attendance_detail("f".into(), key.into())).unwrap();

    let absent: Vec<OdMark> = detail
        .classes
        .iter()
        .filter(|class| class.status == Some(ClassStatus::Absent))
        .map(|class| mark(key, class))
        .collect();
    assert_eq!(absent.len(), 1);
    assert_eq!(core.settings().od_marks, absent);
}

#[test]
fn the_list_counts_only_marks_vtop_still_shows_absent() {
    let clock = ManualClock::at(1_782_000_000_000);
    let (core, _vtop) = signed_in("od-pending", &clock);
    // Each course: what VTOP's summary counts attended, and its history's statuses.
    let courses: [(&str, u32, &[&str]); 4] = [
        ("PENDING1", 1, &["Present", "Absent"]),
        // The OD on the second class applied; the third is a real absence.
        ("APPLIED1", 2, &["Present", "On Duty", "Absent"]),
        // The summary has the OD, the saved history not yet.
        ("BEHIND1", 2, &["Present", "Absent"]),
        ("OLD1", 1, &["Present", "Absent"]),
    ];
    let save = |file: &str, value: serde_json::Value| {
        let path = core.at(format!("{PAGES}/{SEMESTER}/{file}"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, value.to_string()).unwrap();
    };
    let records: Vec<_> = courses
        .iter()
        .map(|(code, attended, statuses)| {
            json!({
                "serial": "1", "category": "", "course_name": code, "course_code": code,
                "course_type": "TH", "faculty_detail": "", "course_id": code,
                "classes_attended": attended.to_string(),
                "total_classes": statuses.len().to_string(),
                "attendance_percentage": "", "attendence_fat_cat": "-", "debar_status": "-",
            })
        })
        .collect();
    save(
        ATTENDANCE,
        json!({ "records": records, "semester_id": SEMESTER, "update_time": 1 }),
    );
    for (code, _, statuses) in courses {
        let rows: Vec<_> = statuses
            .iter()
            .enumerate()
            .map(|(i, status)| {
                json!({
                    "serial": "1", "date": format!("{:02}-11-2026", i + 2), "slot": "A1",
                    "day_time": "MON / 08:00-08:50", "status": status, "remark": "",
                })
            })
            .collect();
        save(
            &format!("{ATTENDANCE_DETAIL}/{code}.theory.json"),
            json!({
                "records": rows, "semester_id": SEMESTER, "update_time": 1,
                "course_id": code, "course_type": "TH",
            }),
        );
    }
    assert_eq!(core.od_pending("f".into()), []);

    // The second class of each is marked; OLD1's mark is from another semester.
    let marks = courses.map(|(code, ..)| {
        let key = format!("{code}.theory");
        let detail = core
            .cached_attendance_detail("f".into(), key.clone())
            .unwrap();
        let second = &detail.classes[detail.classes.len() - 2];
        let mut mark = mark(&key, second);
        if code == "OLD1" {
            mark.day -= 180;
        }
        mark
    });
    core.settings.set(SettingChange::OdMarked {
        on: true,
        marks: marks.into(),
    });
    assert_eq!(
        core.od_pending("f".into()),
        [CourseOdPending {
            key: "PENDING1.theory".into(),
            count: 1,
            label: "100".into(),
        }]
    );
}
