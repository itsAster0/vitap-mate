use std::fs;

use super::*;

fn record(time: &str, venue: &str) -> BiometricRecord {
    BiometricRecord {
        serial: "1".into(),
        punch_date: "18/07/2026".into(),
        punch_time: time.into(),
        venue: venue.into(),
    }
}

/// 2026-07-18.
const DAY: i32 = 20_652;

fn data(records: Vec<BiometricRecord>, update_time: u64) -> BiometricData {
    BiometricData {
        records,
        requested_date: "18/07/2026".into(),
        update_time,
    }
}

#[test]
fn dates_read_as_vtop_writes_them() {
    assert_eq!(vtop_date(DAY), "18/07/2026");
    assert_eq!(vtop_date(0), "01/01/1970");
    assert!(vtop_core::inputs::BiometricDate::parse(&vtop_date(DAY)).is_ok());
}

#[test]
fn punches_sort_newest_first_with_kind_and_place() {
    let day = BiometricDay::new(
        DAY,
        &data(
            vec![
                record("08:05:00", "AB1-FACE-IN-2"),
                record("19:38", "MH2-IN-6-(349)"),
                record("13:1", "MH2-FACE-OUT-5"),
                record("?", "LIBRARY"),
            ],
            0,
        ),
    );
    let times: Vec<_> = day.punches.iter().map(|p| p.minute).collect();
    assert_eq!(times, [Some(1178), Some(781), Some(485), None]);
    let kinds: Vec<_> = day.punches.iter().map(|p| p.kind).collect();
    assert_eq!(
        kinds,
        [
            PunchKind::Entry,
            PunchKind::Exit,
            PunchKind::Entry,
            PunchKind::Other
        ]
    );
    assert_eq!(day.punches[0].place, "MH2");
    assert_eq!(day.punches[3].place, "LIBRARY");
    assert_eq!(day.punches[3].time, "?");
    assert_eq!((day.entries, day.exits), (2, 1));
}

#[test]
fn a_day_is_complete_once_fetched_after_it_ended_in_india() {
    // 2026-07-18 23:59 IST and 2026-07-19 00:00 IST.
    let last_minute = (i64::from(DAY + 1) * 86_400 - 19_800 - 60) as u64;
    assert!(!is_complete(DAY, &data(vec![], last_minute)));
    assert!(is_complete(DAY, &data(vec![], last_minute + 60)));
}

#[test]
fn ranges_are_one_to_fourteen_days() {
    assert_eq!(range(DAY, DAY).unwrap().count(), 1);
    assert_eq!(range(DAY, DAY + 13).unwrap().count(), 14);
    assert!(range(DAY, DAY + 14).is_err());
    assert!(range(DAY, DAY - 1).is_err());
}

#[test]
fn ranges_read_the_days_cached() {
    let dir = std::env::temp_dir().join(format!("vtop-ffi-bio-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join(PAGES).join(DIR)).unwrap();
    // Not `Core::new`: it would point the log at this directory.
    let core = Core::for_test(&dir);
    let ended = (i64::from(DAY + 1) * 86_400) as u64;
    core.write(
        &format!("{PAGES}/{DIR}/{DAY}.json"),
        &data(vec![record("09:00", "AB1-FACE-IN-1")], ended),
    );
    let days = core.cached_biometric_range("f".into(), DAY - 1, DAY + 1);
    assert_eq!(days.len(), 1);
    assert_eq!(
        (days[0].day, days[0].complete, days[0].entries),
        (DAY, true, 1)
    );
    assert_eq!(core.cached_biometric("f".into(), DAY + 1), None);
    let _ = fs::remove_dir_all(&dir);
}
