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
    // "old" ended before from and is no longer wanted; "past" is wanted but over; "moved" is moved later.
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
