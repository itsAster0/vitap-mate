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
mod tests {
    use super::*;

    fn ev(key: &str, start: i64, title: &str) -> SyncEvent {
        SyncEvent {
            key: key.into(),
            title: title.into(),
            start,
            end: start + 10,
            all_day: false,
            location: String::new(),
            description: String::new(),
        }
    }

    fn row(id: i64, event: Option<SyncEvent>) -> CalendarRow {
        CalendarRow { id, event }
    }

    #[test]
    fn inserts_new_updates_changed_deletes_gone_and_duplicates() {
        let rows = vec![
            row(1, Some(ev("a", 100, "a"))),
            row(2, Some(ev("b", 100, "b"))),
            row(3, Some(ev("gone", 100, "gone"))),
            row(4, Some(ev("a", 100, "a"))),
            row(5, None),
        ];
        let wanted = vec![ev("a", 100, "a"), ev("b", 100, "B"), ev("new", 200, "new")];
        let diff = calendar_diff(rows, wanted.clone(), 0);
        assert_eq!(diff.insert, vec![ev("new", 200, "new")]);
        assert_eq!(diff.update, vec![row(2, Some(ev("b", 100, "B")))]);
        assert_eq!(diff.delete, vec![3, 4, 5]);
        // A second sync writes nothing.
        let synced = vec![
            row(1, Some(wanted[0].clone())),
            row(2, Some(wanted[1].clone())),
            row(6, Some(wanted[2].clone())),
        ];
        assert_eq!(calendar_diff(synced, wanted, 0), CalendarDiff::default());
    }

    #[test]
    fn leaves_the_past_alone() {
        let rows = vec![
            row(1, Some(ev("old", 10, "old"))),
            row(2, Some(ev("moved", 10, "moved"))),
        ];
        let diff = calendar_diff(
            rows,
            vec![ev("past", 20, "past"), ev("moved", 500, "moved")],
            100,
        );
        assert!(diff.insert.is_empty());
        assert_eq!(diff.update, vec![row(2, Some(ev("moved", 500, "moved")))]);
        assert!(diff.delete.is_empty());
    }
}
