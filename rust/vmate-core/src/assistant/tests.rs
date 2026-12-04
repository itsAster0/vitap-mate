use super::*;
use vmate_domain::pages::mess_menu::{MessTable, default_meal_windows};

/// 2026-10-01, a Thursday.
const OCT_1: i32 = 20_727;

#[test]
fn mess_day_resolves_the_dish_for_the_date_and_skips_days_off_the_menu() {
    let rows: Vec<Vec<String>> = [
        vec!["MESS MENU FOR THE MONTH OF OCTOBER", "", "", "", ""],
        vec!["Day", "Breakfast", "Lunch", "Snacks", "Dinner"],
        vec![
            "Thu 1, 15, 29",
            "Idli",
            "Aloo Curry (1), Chana (15, 29)",
            "Tea",
            "Dal",
        ],
    ]
    .into_iter()
    .map(|row| row.into_iter().map(String::from).collect())
    .collect();
    let tables = vec![MessTable {
        name: "Veg".into(),
        rows,
    }];
    let menu = read_mess_menu(tables, "Menu".into(), 2026, 9).unwrap();
    let windows = default_meal_windows();
    let day = mess_day(&menu, Some("Gone"), &windows, OCT_1);
    assert_eq!(day["date"], "2026-10-01");
    assert_eq!(day["sheet"], "Veg");
    assert_eq!(day["meals"][1]["meal"], "Lunch");
    assert_eq!(day["meals"][1]["start"], "12:30");
    assert_eq!(day["meals"][1]["dishes"][0]["name"], "Aloo Curry");
    assert_eq!(mess_day(&menu, None, &windows, OCT_1 + 1), Value::Null);
}
