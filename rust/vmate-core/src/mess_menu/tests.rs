use std::fs;

use vmate_domain::pages::mess_menu::{Meal, MessTable};

use super::*;

const NOV_2026_TABLES: &str =
    include_str!("../../../vmate-domain/src/pages/mess_menu/nov_2026.json");

#[derive(serde::Deserialize)]
struct RawTable {
    name: String,
    rows: Vec<Vec<String>>,
}

fn table(name: &str, rows: Vec<Vec<String>>) -> MessTable {
    MessTable {
        name: name.into(),
        rows,
    }
}
fn nov_tables() -> Vec<MessTable> {
    serde_json::from_str::<Vec<RawTable>>(NOV_2026_TABLES)
        .unwrap()
        .into_iter()
        .map(|t| MessTable {
            name: t.name,
            rows: t.rows,
        })
        .collect()
}

/// Unix ms of `minute` past midnight in India on `year`-`month`-`day`.
fn ist_ms(year: i64, month: i64, day: i64, minute: i32) -> i64 {
    crate::now::at(day_number(day, month, year) as i32, minute)
}

#[test]
fn previews_a_menu_before_it_is_saved() {
    let nov10 = ist_ms(2026, 11, 10, 720);
    let p = preview_of(Some(nov_tables()), "menu.xlsx", nov10, None, None);
    assert_eq!(
        (p.month, p.year, p.days, p.issue),
        (Some(11), 2026, 30, None)
    );
    let names: Vec<(&str, MessKind)> = p.sheets.iter().map(|s| (s.name.as_str(), s.kind)).collect();
    assert_eq!(
        names,
        [
            ("Veg & Non-Veg", MessKind::Regular),
            ("Special", MessKind::Special)
        ]
    );
    assert!(p.sample_today);
    assert_eq!(p.sheets[0].sample_day, 10);
    assert_eq!(p.sheets[0].sample[1].meal, Meal::Lunch);
    assert_eq!(
        p.sheets[0].sample[1].items.first().unwrap().name,
        "Carrot & Cucumber Salad"
    );
    // The saved sheet, a loose match of it, else the first.
    let suggested = |saved: Option<&str>| {
        preview_of(Some(nov_tables()), "menu.xlsx", nov10, saved, None).suggested
    };
    assert_eq!(suggested(None), 0);
    assert_eq!(suggested(Some("Special")), 1);
    assert_eq!(suggested(Some("special mess")), 1);
    assert_eq!(suggested(Some("Hostel B")), 0);

    // A month already over still reads, from its first day.
    let dec5 = ist_ms(2026, 12, 5, 600);
    let old = preview_of(Some(nov_tables()), "menu.xlsx", dec5, None, None);
    assert_eq!(old.issue, Some(MessIssue::OldMonth { menu_month: 11 }));
    assert!(!old.sample_today);
    assert_eq!(old.sheets[1].sample_day, 1);

    let issue = |tables: Option<Vec<MessTable>>, name: &str| {
        let p = preview_of(tables, name, nov10, None, None);
        assert!(p.sheets.is_empty());
        p.issue
    };
    let junk = vec![table("S", vec![vec!["a".into(), "b".into()]])];
    assert_eq!(issue(Some(junk), "fees.xlsx"), Some(MessIssue::NotAMenu));
    assert_eq!(issue(None, "menu.xls"), Some(MessIssue::NotXlsx));
    assert_eq!(issue(None, "menu.ods"), Some(MessIssue::NotXlsx));
    assert_eq!(issue(None, "menu.pdf"), Some(MessIssue::Document));
    assert_eq!(issue(None, "IMG_2041.jpg"), Some(MessIssue::Document));
}

fn saved_doc(id: &str, file: &str, kind: DocKind) -> Doc {
    Doc {
        id: id.into(),
        name: file.rsplit_once('.').unwrap().0.into(),
        file: file.into(),
        uri: Some(format!("content://test/{id}")),
        kind,
        size: 1,
        source: "import".into(),
        added_at: 1,
        last_opened_at: None,
        as_mess_menu: false,
        page: 0,
        zoom: 1.0,
    }
}

#[test]
fn one_menu_in_use_and_where_its_month_stands() {
    use crate::Core;
    use vmate_domain::foundations::docs::DocKind;
    let dir = std::env::temp_dir().join(format!("vmate-core-mess-today-{}", std::process::id()));
    // A leftover from an earlier run would hold its menu.
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let core = Core::for_test(&dir);
    let f = || "f".to_owned();
    let today = |ms| core.mess_today(f(), ms);
    let nov10 = ist_ms(2026, 11, 10, 720);
    assert_eq!(today(nov10), MessToday::NoMenu);

    core.doc_add(
        f(),
        saved_doc("oct", "Menu October 2026.xlsx", DocKind::Spreadsheet),
    );
    core.doc_add(
        f(),
        saved_doc("nov", "Menu November 2026.xlsx", DocKind::Spreadsheet),
    );
    core.doc_add(f(), saved_doc("pdf", "Menu.pdf", DocKind::Pdf));
    // Marked before its sheets were kept here: Kotlin reads it once.
    core.doc_set_mess_menu(f(), "oct".into(), true);
    assert!(matches!(today(nov10), MessToday::Unread { doc } if doc.id == "oct"));

    let docs = core.mess_menu_use(
        f(),
        "nov".into(),
        Some(nov_tables()),
        Some("Special".into()),
    );
    let marked: Vec<&str> = docs
        .iter()
        .filter(|d| d.as_mess_menu)
        .map(|d| d.id.as_str())
        .collect();
    assert_eq!(marked, ["nov"]);
    let phase = |ms| match today(ms) {
        MessToday::Set {
            source: MessSource::Table { sheet, .. },
            phase,
            ..
        } => {
            assert_eq!(sheet, 1, "the saved sheet");
            phase
        }
        other => panic!("not a table menu: {other:?}"),
    };
    let day = |d| day_number(d, 11, 2026) as i32;
    assert_eq!(phase(nov10), MessPhase::Ready);
    assert_eq!(
        phase(ist_ms(2026, 11, 28, 600)),
        MessPhase::EndsSoon {
            days_left: 2,
            last_day: day(30)
        }
    );
    assert_eq!(
        phase(ist_ms(2026, 10, 30, 600)),
        MessPhase::NotStarted { starts_day: day(1) }
    );
    let dec2 = ist_ms(2026, 12, 2, 600);
    let ended = |remind| MessPhase::Ended {
        menu_month: 11,
        remind,
    };
    assert_eq!(phase(dec2), ended(true));
    core.mess_snooze(f(), dec2);
    assert_eq!(phase(dec2 + 3_600_000), ended(false));
    assert_eq!(phase(ist_ms(2026, 12, 3, 600)), ended(true));

    // A PDF shown as the menu takes over; the spreadsheet stays a plain file.
    let docs = core.mess_menu_use(f(), "pdf".into(), None, None);
    assert_eq!(docs.iter().filter(|d| d.as_mess_menu).count(), 1);
    assert!(matches!(
        today(nov10),
        MessToday::Set { doc, source: MessSource::Document, phase: MessPhase::Ready } if doc.id == "pdf"
    ));
    // Best effort: the next run clears it first.
    let _ = fs::remove_dir_all(&dir);
}
