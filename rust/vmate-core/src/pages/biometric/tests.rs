use std::fs;

use vtop_client::types::BiometricRecord;

use super::*;

/// 2026-07-18.
const DAY: i32 = 20_652;

fn record(time: &str, venue: &str) -> BiometricRecord {
    BiometricRecord {
        serial: "1".into(),
        punch_date: "18/07/2026".into(),
        punch_time: time.into(),
        venue: venue.into(),
    }
}

fn data(records: Vec<BiometricRecord>, update_time: u64) -> BiometricData {
    BiometricData {
        records,
        requested_date: "18/07/2026".into(),
        update_time,
    }
}

#[test]
fn ranges_read_the_days_cached() {
    let dir = std::env::temp_dir().join(format!("vmate-core-bio-{}", std::process::id()));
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
