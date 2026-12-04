//! What a phone calendar sync writes: the difference between the app's "Vitap Mate" calendar
//! rows and the events it wants there. Kotlin reads and writes the rows (CalendarContract).

use std::collections::{HashMap, HashSet};

/// An event the calendar sync writes; `key` stays the same across syncs. Times are epoch ms.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SyncEvent {
    pub key: String,
    pub title: String,
    pub start: i64,
    pub end: i64,
    #[cfg_attr(feature = "uniffi", uniffi(default = false))]
    pub all_day: bool,
    #[cfg_attr(feature = "uniffi", uniffi(default = ""))]
    pub location: String,
    #[cfg_attr(feature = "uniffi", uniffi(default = ""))]
    pub description: String,
}

/// One row of the calendar: its id and what it holds (None without a key).
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CalendarRow {
    pub id: i64,
    pub event: Option<SyncEvent>,
}

/// What a sync writes: `insert` new events, `update` changed rows, `delete` row ids.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CalendarDiff {
    pub insert: Vec<SyncEvent>,
    pub update: Vec<CalendarRow>,
    pub delete: Vec<i64>,
}

/// From the calendar's `rows` to `wanted`. What ends before `from` is left alone: a past row
/// stays unless `wanted` moves it later, and a past event isn't written. A row without a key,
/// or a second row with the same key, goes.
pub fn calendar_diff(rows: Vec<CalendarRow>, wanted: Vec<SyncEvent>, from: i64) -> CalendarDiff {
    // By key, the last of a key wins, in the order keys first came.
    let mut order: Vec<String> = Vec::new();
    let mut want: HashMap<String, SyncEvent> = HashMap::new();
    for event in wanted.into_iter().filter(|event| event.end >= from) {
        if !want.contains_key(&event.key) {
            order.push(event.key.clone());
        }
        want.insert(event.key.clone(), event);
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut diff = CalendarDiff::default();
    for CalendarRow { id, event: row } in rows {
        match row.map(|row| (want.get(&row.key), row)) {
            Some((None, row)) if row.end < from => {
                seen.insert(row.key);
            }
            Some((Some(wanted), row)) if seen.insert(row.key.clone()) => {
                if *wanted != row {
                    diff.update.push(CalendarRow {
                        id,
                        event: Some(wanted.clone()),
                    });
                }
            }
            _ => diff.delete.push(id),
        }
    }
    diff.insert = order
        .into_iter()
        .filter(|key| !seen.contains(key))
        .filter_map(|key| want.remove(&key))
        .collect();
    diff
}

#[cfg(test)]
mod tests;
