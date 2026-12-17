use std::fs;

use vtop_client::types::{AttendanceData, AttendanceRecord};

use super::*;
use crate::{ATTENDANCE, PAGES, SELECTED};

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
fn core_records_only_after_a_primed_copy() {
    let dir = std::env::temp_dir().join(format!("changes-core-{}", std::process::id()));
    fs::create_dir_all(dir.join(format!("{PAGES}/S"))).unwrap();
    let core = Core::for_test(&dir);
    core.write_plain(SELECTED, &"S".to_string());
    let file = format!("{PAGES}/S/{ATTENDANCE}");
    // First copy, then the same again: nothing.
    core.write(&file, &att("30", "36", "84%"));
    core.write(&file, &att("30", "36", "84%"));
    assert_eq!(core.unseen_changes("t".into()), 0);
    core.write(&file, &att("31", "37", "84%"));
    assert_eq!(core.unseen_changes("t".into()), 1);
    let delta = core.changes("t".into())[0].delta.clone().unwrap();
    assert_eq!(
        (delta.before.as_deref(), delta.after.as_str()),
        (Some("84%"), "84%")
    );
    assert_eq!(core.unseen_change_ids("t".into()).len(), 1);
    // Another page leaves it new; its own page sees it.
    core.mark_page_seen("t".into(), ChangeKind::Marks);
    assert_eq!(core.unseen_changes("t".into()), 1);
    core.mark_page_seen("t".into(), ChangeKind::Attendance);
    assert_eq!(core.unseen_changes("t".into()), 0);
    std::thread::sleep(std::time::Duration::from_millis(2));
    core.write(&file, &att("32", "39", "82%"));
    assert_eq!(core.unseen_changes("t".into()), 1);
    core.mark_changes_seen("t".into());
    assert_eq!(core.unseen_changes("t".into()), 0);
    assert_eq!(core.changes("t".into()).len(), 2);
    core.clear_changes("t".into());
    assert!(core.changes("t".into()).is_empty());
    let _ = fs::remove_dir_all(dir);
}

#[cfg(unix)]
#[test]
fn unchanged_refresh_skips_rewriting_changes_json() {
    use std::os::unix::fs::MetadataExt;

    let dir = std::env::temp_dir().join(format!("changes-no-fsync-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join(format!("{PAGES}/S"))).unwrap();
    let core = Core::for_test(&dir);
    core.write_plain(SELECTED, &"S".to_string());
    let file = format!("{PAGES}/S/{ATTENDANCE}");
    // First write primes changes.json.
    core.write(&file, &att("30", "36", "84%"));
    let inode_after_prime = fs::metadata(core.at(FILE)).unwrap().ino();
    // Unchanged refresh must not call write_atomic (which would allocate a new inode).
    core.write(&file, &att("30", "36", "84%"));
    assert_eq!(
        fs::metadata(core.at(FILE)).unwrap().ino(),
        inode_after_prime
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn notification_watermark_uses_24h_default_filters_kinds_and_advances_only_after_posted() {
    use std::sync::Arc;

    use crate::runtime::{Clock, ManualClock};
    use vmate_domain::policy::settings_rows::SettingChange;

    let dir = std::env::temp_dir().join(format!("vmate-core-notify-wm-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let clock = ManualClock::default();
    // Place "now" at day 10 so now - 24h is well above 0.
    clock.advance(10 * 86_400_000);
    let now = clock.now_ms();
    let core = Core::for_test_with_clock(&dir, crate::Shared::default(), Arc::new(clock.clone()));

    let mk = |id: &str, kind: ChangeKind, at_ms: i64| Change {
        id: id.into(),
        kind,
        at_ms,
        title: format!("Course {id}"),
        body: "Updated".into(),
        course_key: None,
        semester: Some("AP1".into()),
        urgent: false,
        delta: None,
    };
    core.update_store(|store| {
        store.changes = vec![
            mk("new-att", ChangeKind::Attendance, now - 1_000),
            mk("new-marks", ChangeKind::Marks, now - 60_000),
            mk("at-24h-edge", ChangeKind::Exams, now - 86_400_000),
            mk("old-25h", ChangeKind::Attendance, now - 90_000_000),
        ];
    });
    // Mute marks notifications.
    core.settings.set(SettingChange::Notifies {
        kind: ChangeKind::Marks,
        on: false,
    });

    // First run: 24 h default lookback (strictly greater than now - 24h), filtered by kind.
    let batch = core.changes_to_notify("f1".into());
    assert_eq!(batch.watermark_ms, now);
    assert_eq!(
        batch
            .changes
            .iter()
            .map(|c| c.id.as_str())
            .collect::<Vec<_>>(),
        vec!["new-att"]
    );

    // Calling again before reporting posted must return the same batch (watermark unchanged).
    let again = core.changes_to_notify("f2".into());
    assert_eq!(again.changes, batch.changes);

    // Once Kotlin reports posted, the watermark advances and persists on disk.
    core.mark_changes_notified("f2".into(), batch.watermark_ms);
    let after = core.changes_to_notify("f3".into());
    assert!(after.changes.is_empty());

    // A reopened Core sees the persisted watermark and notifies only newer changes.
    clock.advance(5_000);
    let later = clock.now_ms();
    let reopened =
        Core::for_test_with_clock(&dir, crate::Shared::default(), Arc::new(clock.clone()));
    reopened.update_store(|store| {
        store
            .changes
            .insert(0, mk("after-wm", ChangeKind::Timetable, later - 100));
    });
    let next = reopened.changes_to_notify("f4".into());
    assert_eq!(next.watermark_ms, later);
    assert_eq!(
        next.changes
            .iter()
            .map(|c| c.id.as_str())
            .collect::<Vec<_>>(),
        vec!["after-wm"]
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn corrections_read_by_the_name_marks_give() {
    use vtop_client::types::{FullAttendanceData, FullAttendanceRecord, MarksData, MarksRecord};

    use crate::pages::marks::MARKS;

    let dir = std::env::temp_dir().join(format!("changes-names-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let detail = vtop_client::spec::FULL_ATTENDANCE.file;
    fs::create_dir_all(dir.join(format!("{PAGES}/S/{detail}"))).unwrap();
    let core = Core::for_test(&dir);
    core.write_plain(SELECTED, &"S".to_string());
    let marks = MarksData {
        records: vec![MarksRecord {
            serial: "1".into(),
            coursecode: "CSE4007".into(),
            coursetitle: "Digital Image Processing".into(),
            coursetype: "ETH".into(),
            faculity: String::new(),
            slot: String::new(),
            marks: vec![],
        }],
        semester_id: "S".into(),
        update_time: 0,
    };
    core.write(&format!("{PAGES}/S/{MARKS}"), &marks);
    let history = |status: &str| FullAttendanceData {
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
    let file = format!("{PAGES}/S/{detail}/CSE4007.theory.json");
    core.write(&file, &history("Absent"));
    core.write(&file, &history("On Duty"));
    let changes = core.changes("t".into());
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].title, "Digital Image Processing (Theory)");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn attendance_urgent_clears_on_in_place_correction_and_recovery_and_upgrade() {
    let dir = std::env::temp_dir().join(format!("changes-urgent-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join(format!("{PAGES}/S"))).unwrap();
    let core = Core::for_test(&dir);
    core.write_plain(SELECTED, &"S".to_string());
    let file = format!("{PAGES}/S/{ATTENDANCE}");

    // 1. In-place correction (held == 0): 2/2 (100%) -> 2/3 (67%, urgent) -> 3/3 (100%, resolved).
    core.write(&file, &att("2", "2", "100%"));
    core.write(&file, &att("2", "3", "67%"));
    let changes = core.changes("t".into());
    assert_eq!(changes.len(), 1);
    assert!(changes[0].urgent);

    core.write(&file, &att("3", "3", "100%"));
    let after_fix = core.changes("t".into());
    assert_eq!(after_fix.len(), 1, "historical drop row stays in inbox");
    assert!(
        !after_fix[0].urgent,
        "in-place correction back to 100% clears urgent"
    );

    // 2. Recovery by attending more classes: 3/3 -> 3/5 (60%, urgent) -> 6/8 (75%, resolved).
    core.write(&file, &att("3", "5", "60%"));
    assert_eq!(
        core.changes("t".into()).iter().filter(|c| c.urgent).count(),
        1
    );
    core.write(&file, &att("6", "8", "75%"));
    let after_recovery = core.changes("t".into());
    assert!(
        after_recovery.iter().all(|c| !c.urgent),
        "reaching 75% clears urgent"
    );
    assert!(after_recovery[0].body.starts_with("Attendance back at 75%"));

    // 3. Upgrade self-heal: stale urgent: true already in changes.json while attendance.json is 75%.
    core.update_store(|store| {
        if let Some(last) = store.changes.last_mut() {
            last.urgent = true;
        }
    });
    assert!(core.store().changes.iter().any(|c| c.urgent));
    let healed = core.changes("t".into());
    assert!(
        healed.iter().all(|c| !c.urgent),
        "opening Changes immediately clears stale urgent against cached attendance"
    );
    assert!(
        core.store().changes.iter().all(|c| !c.urgent),
        "cleared urgent flag is persisted"
    );
    let _ = fs::remove_dir_all(&dir);
}
