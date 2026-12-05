//! Biometric history: each day's face and fingerprint punches, newest first,
//! as entries, exits or plain punches with their place.

use vtop_proto::dates;
use vtop_proto::types::{BiometricData, BiometricRecord};
use vtop_proto::{VtopError, VtopResult};

/// The most days a range covers.
pub const MAX_RANGE_DAYS: i32 = 14;

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct BiometricDay {
    /// Days since 1970-01-01, in India.
    pub day: i32,
    /// Unix seconds.
    pub updated_at: i64,
    /// Fetched after the day ended in India: VTOP adds no more punches, so
    /// a range serves it from the cache.
    pub complete: bool,
    /// Newest first.
    pub punches: Vec<Punch>,
    pub entries: i32,
    pub exits: i32,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub struct Punch {
    /// Minutes since midnight; none when VTOP's time doesn't read as one.
    pub minute: Option<i32>,
    /// VTOP's time ("13:16:05"), for when `minute` is none.
    pub time: String,
    pub kind: PunchKind,
    /// "MH2" of "MH2-FACE-IN-5".
    pub place: String,
    /// VTOP's venue, as given.
    pub venue: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", boltffi::data)]
pub enum PunchKind {
    Entry,
    Exit,
    Other,
}

/// `from..=to`, checked to be 1..=[`MAX_RANGE_DAYS`] days.
pub fn validate_range(from: i32, to: i32) -> VtopResult<std::ops::RangeInclusive<i32>> {
    if to < from || to - from >= MAX_RANGE_DAYS {
        return Err(VtopError::ConfigurationError(format!(
            "Pick a range between 1 and {MAX_RANGE_DAYS} days."
        )));
    }
    Ok(from..=to)
}

/// Days since 1970-01-01 → VTOP's "DD/MM/YYYY".
pub fn vtop_date(day: i32) -> String {
    let (year, month, date) = dates::civil_date(i64::from(day));
    format!("{date:02}/{month:02}/{year:04}")
}

/// Fetched once `day` was over in India.
pub fn is_complete(day: i32, data: &BiometricData) -> bool {
    dates::ist_day_from_secs(data.update_time as i64) > i64::from(day)
}

impl BiometricDay {
    pub fn new(day: i32, data: &BiometricData) -> Self {
        let mut punches: Vec<(i32, Punch)> = data
            .records
            .iter()
            .map(|record| (seconds(&record.punch_time), Punch::from(record)))
            .collect();
        punches.sort_by_key(|(seconds, _)| std::cmp::Reverse(*seconds));
        let punches: Vec<Punch> = punches.into_iter().map(|(_, punch)| punch).collect();
        let count = |kind| punches.iter().filter(|punch| punch.kind == kind).count() as i32;
        Self {
            day,
            updated_at: data.update_time as i64,
            complete: is_complete(day, data),
            entries: count(PunchKind::Entry),
            exits: count(PunchKind::Exit),
            punches,
        }
    }
}

impl From<&BiometricRecord> for Punch {
    fn from(record: &BiometricRecord) -> Self {
        let venue = record.venue.trim().to_string();
        let upper = venue.to_uppercase();
        let has_token = |want: &str| {
            upper
                .split(|c: char| !c.is_ascii_alphanumeric())
                .any(|token| token == want)
        };
        let kind = if has_token("OUT") {
            PunchKind::Exit
        } else if has_token("IN") {
            PunchKind::Entry
        } else {
            PunchKind::Other
        };
        Self {
            minute: minute(&record.punch_time),
            time: record.punch_time.trim().to_string(),
            kind,
            place: venue
                .split('-')
                .next()
                .unwrap_or_default()
                .trim()
                .to_string(),
            venue,
        }
    }
}

/// "13:16:05" → 796; VTOP sometimes drops the minute's leading zero ("13:1").
fn minute(time: &str) -> Option<i32> {
    let mut parts = time.trim().split(':');
    let hour: i32 = parts.next()?.trim().parse().ok()?;
    let minute: i32 = parts.next()?.trim().parse().ok()?;
    ((0..24).contains(&hour) && (0..60).contains(&minute)).then_some(hour * 60 + minute)
}

/// Seconds since midnight, for ordering; unreadable parts count as 0.
fn seconds(time: &str) -> i32 {
    let mut parts = time
        .trim()
        .split(':')
        .map(|part| part.trim().parse::<i32>().unwrap_or(0));
    (0..3).fold(0, |total, _| total * 60 + parts.next().unwrap_or(0))
}

#[cfg(test)]
mod tests {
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
        assert!(vtop_proto::inputs::BiometricDate::parse(&vtop_date(DAY)).is_ok());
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
    fn punch_kind_matches_word_and_hyphen_boundaries_without_false_positives() {
        for (venue, expected) in [
            ("MH2-IN", PunchKind::Entry),
            ("GATE OUT", PunchKind::Exit),
            ("AB1-FACE-IN-2", PunchKind::Entry),
            ("OUT-GATE", PunchKind::Exit),
            ("MAIN-GATE", PunchKind::Other),
            ("ADMIN-BLOCK", PunchKind::Other),
        ] {
            let punch = Punch::from(&record("10:00", venue));
            assert_eq!(punch.kind, expected, "{venue}");
        }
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
        assert_eq!(validate_range(DAY, DAY).unwrap().count(), 1);
        assert_eq!(validate_range(DAY, DAY + 13).unwrap().count(), 14);
        assert!(validate_range(DAY, DAY + 14).is_err());
        assert!(validate_range(DAY, DAY - 1).is_err());
    }
}
