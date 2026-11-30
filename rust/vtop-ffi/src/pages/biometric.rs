//! Biometric history: each day's face and fingerprint punches, newest first,
//! as entries, exits or plain punches with their place. Cached per account
//! and day (`pages/biometric/<epoch day>.json`; signing out removes
//! `pages/`), so a range reuses the days it already has. Port of the Flutter
//! app's `lib/features/biometric/` (`biometric_history_page.dart`).

use tracing::info;
use vtop_core::VtopError;
use vtop_core::types::{BiometricData, BiometricRecord};

use crate::page_watch::PageId;
use crate::pages::records;
use crate::{Core, CoreError, PAGES, traced, traced_sync};

const DIR: &str = vtop_core::spec::BIOMETRIC.file;

/// The most days a range covers, one VTOP request per day not cached (as
/// the MCP's get_biometric_range).
const MAX_RANGE_DAYS: i32 = 14;

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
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

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PunchKind {
    Entry,
    Exit,
    Other,
}

#[uniffi::export]
impl Core {
    /// `day`'s cached punches (days since 1970-01-01, in India).
    pub fn cached_biometric(&self, flow: String, day: i32) -> Option<BiometricDay> {
        traced_sync("cached_biometric", &flow, || {
            Ok(self
                .cached_day(day)
                .map(|data| logged(BiometricDay::new(day, &data))))
        })
        .ok()
        .flatten()
    }

    /// Whether a picked `day` is worth fetching again: its saved copy was fetched before the day
    /// ended (VTOP may add punches) and not within the last minute.
    pub fn biometric_refetch(&self, flow: String, day: i32) -> bool {
        let now = self.shared.runtime.clock().now_ms() / 1000;
        self.cached_biometric(flow, day)
            .is_some_and(|d| !d.complete && now - d.updated_at >= 60)
    }

    /// Fetches `day`'s punches and caches them.
    pub async fn fetch_biometric(&self, flow: String, day: i32) -> Result<BiometricDay, CoreError> {
        traced("fetch_biometric", &flow, async {
            Ok(logged(BiometricDay::new(day, &self.fetch_day(day).await?)))
        })
        .await
    }

    /// The cached days from `from` to `to` (both included), oldest first;
    /// days never fetched are left out.
    pub fn cached_biometric_range(&self, flow: String, from: i32, to: i32) -> Vec<BiometricDay> {
        traced_sync("cached_biometric_range", &flow, || {
            let days: Vec<_> = range(from, to)?
                .filter_map(|day| {
                    self.cached_day(day)
                        .map(|data| BiometricDay::new(day, &data))
                })
                .collect();
            info!(days = days.len(), "biometric range cached");
            Ok(days)
        })
        .unwrap_or_default()
    }

    /// Every day from `from` to `to` (both included, at most 14), oldest
    /// first: complete days from the cache, the others fetched one at a
    /// time and cached.
    pub async fn fetch_biometric_range(
        &self,
        flow: String,
        from: i32,
        to: i32,
    ) -> Result<Vec<BiometricDay>, CoreError> {
        traced("fetch_biometric_range", &flow, async {
            let mut days = Vec::new();
            let mut fetched = 0;
            for day in range(from, to)? {
                let data = match self.cached_day(day).filter(|data| is_complete(day, data)) {
                    Some(data) => data,
                    None => {
                        fetched += 1;
                        self.fetch_day(day).await?
                    }
                };
                days.push(BiometricDay::new(day, &data));
            }
            info!(
                days = days.len(),
                fetched,
                punches = days.iter().map(|day| day.punches.len()).sum::<usize>(),
                "biometric range"
            );
            Ok(days)
        })
        .await
    }
}

impl Core {
    pub(crate) fn cached_day(&self, day: i32) -> Option<BiometricData> {
        self.read_kept(&format!("{PAGES}/{DIR}/{day}.json"))
    }

    pub(crate) async fn fetch_day(&self, day: i32) -> Result<BiometricData, CoreError> {
        let text = vtop_date(day);
        self.saved_as(
            Some(self.run_key(PageId::Biometric, day.to_string())),
            &vtop_core::spec::BIOMETRIC,
            None,
            &[("date", &text)],
            Some(format!("{PAGES}/{DIR}/{day}.json")),
        )
        .await
    }
}

/// `from..=to`, checked.
fn range(from: i32, to: i32) -> Result<std::ops::RangeInclusive<i32>, CoreError> {
    if to < from || to - from >= MAX_RANGE_DAYS {
        return Err(VtopError::ConfigurationError(format!(
            "a range is 1 to {MAX_RANGE_DAYS} days, from first to last"
        ))
        .into());
    }
    Ok(from..=to)
}

/// Counts only: never a time or place.
fn logged(day: BiometricDay) -> BiometricDay {
    info!(
        punches = day.punches.len(),
        entries = day.entries,
        exits = day.exits,
        complete = day.complete,
        "biometric"
    );
    day
}

/// Days since 1970-01-01 → VTOP's "DD/MM/YYYY".
pub(crate) fn vtop_date(day: i32) -> String {
    let iso = records::civil_date(i64::from(day)); // "YYYY-MM-DD"
    let mut parts = iso.split('-');
    let (year, month, date) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    format!("{date}/{month}/{year}")
}

/// Fetched once `day` was over in India.
pub(crate) fn is_complete(day: i32, data: &BiometricData) -> bool {
    ((data.update_time as i64 + 19_800).div_euclid(86_400)) > i64::from(day)
}

impl BiometricDay {
    pub(crate) fn new(day: i32, data: &BiometricData) -> Self {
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
        let kind = if upper.contains("-OUT-") {
            PunchKind::Exit
        } else if upper.contains("-IN-") {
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
mod tests;
