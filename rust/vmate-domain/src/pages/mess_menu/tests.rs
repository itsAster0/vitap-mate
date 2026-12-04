use super::*;

fn sample_rows() -> Vec<Vec<String>> {
    vec![
        vec![
            "VIT-AP MESS MENU FOR THE MONTH OF OCTOBER".into(),
            "".into(),
            "".into(),
            "".into(),
            "".into(),
        ],
        vec![
            "Day".into(),
            "Breakfast".into(),
            "Lunch".into(),
            "Snacks".into(),
            "Dinner".into(),
        ],
        vec![
            "Thu\n1, 15, 29".into(),
            "Idli".into(),
            "Aloo Mutter Curry (1), Chickpea Masala (15, 29)".into(),
            "Samosa (2)".into(),
            "Chicken Curry (Non-Veg)".into(),
        ],
        vec![
            "".into(),
            "Chutney".into(),
            "Rice".into(),
            "".into(),
            "Curd".into(),
        ],
        vec![
            "Fri 2, 16".into(),
            "Dosa".into(),
            "Dal".into(),
            "Tea".into(),
            "Paneer".into(),
        ],
        vec![
            "Instructions".into(),
            "".into(),
            "".into(),
            "".into(),
            "".into(),
        ],
        vec![
            "1. Carry your ID card\n2. No outside food".into(),
            "".into(),
            "".into(),
            "".into(),
            "".into(),
        ],
    ]
}

fn table(name: &str, rows: Vec<Vec<String>>) -> MessTable {
    MessTable {
        name: name.into(),
        rows,
    }
}

fn item(name: &str) -> MessItem {
    MessItem {
        name: name.into(),
        non_veg: false,
    }
}

fn non_veg_item(name: &str) -> MessItem {
    MessItem {
        name: name.into(),
        non_veg: true,
    }
}

fn item_names(sheet: &MessSheet, day: i32, meal: Meal) -> Vec<String> {
    sheet
        .items_for(day, meal)
        .into_iter()
        .map(|i| i.name)
        .collect()
}

fn block_of(sheet: &MessSheet, day: i32) -> Option<Vec<i32>> {
    sheet
        .days
        .iter()
        .find(|d| d.day == day)
        .map(|d| d.block.clone())
}

#[test]
fn parses_month_blocks_and_instructions() {
    let menu = parse_mess_menu(
        vec![
            table("Veg & Non-Veg ", sample_rows()),
            table("Notes", vec![vec!["nothing".into()]]),
        ],
        None,
    )
    .unwrap();
    assert_eq!(menu.sheets.len(), 1);
    let sheet = &menu.sheets[0];
    assert_eq!(sheet.name, "Veg & Non-Veg");
    assert_eq!(menu.month, Some(10));
    assert_eq!(block_of(sheet, 15), Some(vec![1, 15, 29]));
    assert_eq!(
        item_names(sheet, 29, Meal::Breakfast),
        vec!["Idli", "Chutney"]
    );
    assert_eq!(
        sheet.instructions,
        vec!["Carry your ID card", "No outside food"]
    );
    assert_eq!(item_names(sheet, 16, Meal::Breakfast), vec!["Dosa"]);
}

#[test]
fn resolves_date_variants_quantities_and_non_veg() {
    let sheet = parse_mess_menu(vec![table("M", sample_rows())], None)
        .unwrap()
        .sheets
        .into_iter()
        .next()
        .unwrap();
    assert_eq!(
        sheet.items_for(1, Meal::Lunch),
        vec![item("Aloo Mutter Curry"), item("Rice")]
    );
    assert_eq!(
        sheet.items_for(15, Meal::Lunch),
        vec![item("Chickpea Masala"), item("Rice")]
    );
    assert_eq!(sheet.items_for(1, Meal::Snacks), vec![item("Samosa (2)")]);
    assert_eq!(
        sheet.items_for(1, Meal::Dinner)[0],
        non_veg_item("Chicken Curry")
    );
    assert_eq!(
        resolve_mess_item("Kheer (1)".into(), 15, vec![1, 15, 29]),
        None
    );
}

#[test]
fn refuses_other_spreadsheets() {
    let err =
        parse_mess_menu(vec![table("S", vec![vec!["a".into(), "b".into()]])], None).unwrap_err();
    assert_eq!(
        err,
        MessMenuError::Format {
            reason: "This spreadsheet doesn't look like a mess menu.".into()
        }
    );
}

#[test]
fn meal_windows_round_trip_and_fall_back() {
    let defaults = default_meal_windows();
    assert_eq!(
        encode_meal_windows(defaults.clone()),
        "435-540,750-840,990-1095,1155-1260"
    );
    let mut custom = defaults.clone();
    custom[1] = MealWindow {
        start: 700,
        end: 800,
    };
    assert_eq!(
        decode_meal_windows(Some(encode_meal_windows(custom.clone()))),
        custom
    );
    assert_eq!(decode_meal_windows(Some("junk".into())), defaults);
    assert_eq!(decode_meal_windows(None), defaults);
}

#[test]
fn current_or_next_meal_and_year() {
    let defaults = default_meal_windows();
    assert_eq!(
        current_or_next_meal(0, defaults.clone()),
        Some(Meal::Breakfast)
    );
    assert_eq!(
        current_or_next_meal(9 * 60, defaults.clone()),
        Some(Meal::Lunch)
    );
    assert_eq!(current_or_next_meal(21 * 60, defaults), None);
    assert_eq!(
        mess_menu_year(Some(10), "Menu October 2025", 2026, 11),
        2025
    );
    assert_eq!(mess_menu_year(Some(1), "Menu", 2026, 11), 2027);
    assert_eq!(mess_menu_year(Some(12), "Menu", 2026, 2), 2025);
    assert_eq!(mess_menu_year(None, "Menu", 2026, 2), 2026);
}

#[test]
fn weekday_decides_conflicting_dates_and_fills_the_fortnight() {
    // November 2026 starts on a Sunday: 10 and 24 are Tuesdays, 25 a Wednesday, 26 a Thursday.
    let rows = vec![
        vec![
            "MESS MENU FOR THE MONTH OF NOVEMBER".into(),
            "".into(),
            "".into(),
            "".into(),
            "".into(),
        ],
        vec![
            "Day".into(),
            "Breakfast".into(),
            "Lunch".into(),
            "Snacks".into(),
            "Dinner".into(),
        ],
        vec![
            "Tue\n10, 25".into(),
            "Dosa".into(),
            "".into(),
            "".into(),
            "".into(),
        ],
        vec![
            "Wed / 11, 26".into(),
            "Vada".into(),
            "".into(),
            "".into(),
            "".into(),
        ],
        vec![
            "Thu      12, 26".into(),
            "Poori".into(),
            "".into(),
            "".into(),
            "".into(),
        ],
    ];
    let sheet = parse_mess_menu(vec![table("M", rows.clone())], Some(2026))
        .unwrap()
        .sheets
        .into_iter()
        .next()
        .unwrap();
    assert_eq!(item_names(&sheet, 24, Meal::Breakfast), vec!["Dosa"]);
    assert_eq!(item_names(&sheet, 25, Meal::Breakfast), vec!["Vada"]);
    assert_eq!(item_names(&sheet, 26, Meal::Breakfast), vec!["Poori"]);
    assert_eq!(block_of(&sheet, 24), Some(vec![10, 24]));
    // Without the year, the dates stay as listed and the first block keeps a duplicate.
    let raw = parse_mess_menu(vec![table("M", rows)], None)
        .unwrap()
        .sheets
        .into_iter()
        .next()
        .unwrap();
    assert_eq!(item_names(&raw, 25, Meal::Breakfast), vec!["Dosa"]);
    assert_eq!(item_names(&raw, 26, Meal::Breakfast), vec!["Vada"]);
}

#[derive(serde::Deserialize)]
struct RawTable {
    name: String,
    rows: Vec<Vec<String>>,
}

#[test]
fn reads_the_november_2026_menu() {
    let tables: Vec<MessTable> = serde_json::from_str::<Vec<RawTable>>(NOV_2026_TABLES)
        .unwrap()
        .into_iter()
        .map(|t| MessTable {
            name: t.name,
            rows: t.rows,
        })
        .collect();
    let menu = parse_mess_menu(tables, Some(2026)).unwrap();
    let names: Vec<&str> = menu.sheets.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["Veg & Non-Veg", "Special"]);
    assert_eq!(menu.month, Some(11));
    let sheet = &menu.sheets[0];
    // Every date of the month has exactly one block.
    let day_keys: Vec<i32> = sheet.days.iter().map(|d| d.day).collect();
    assert_eq!(day_keys, (1..=30).collect::<Vec<_>>());
    assert_eq!(block_of(sheet, 8), Some(vec![8, 22]));
    let breakfast8 = sheet.items_for(8, Meal::Breakfast);
    assert_eq!(breakfast8.first().unwrap().name, "Shavige Bath");
    assert_eq!(breakfast8.last().unwrap(), &non_veg_item("Egg Bhurji"));
    assert_eq!(
        sheet.items_for(8, Meal::Snacks).first().unwrap().name,
        "Dahi Papdi Chat"
    );
    assert_eq!(
        sheet.items_for(24, Meal::Breakfast).first().unwrap().name,
        "Ghee Podi Dosa (2 Pcs Thin)"
    );
    assert_eq!(
        sheet.items_for(25, Meal::Breakfast).first().unwrap().name,
        "Methu Vada (Big size 3pcs, if not 4pcs)"
    );
    assert_eq!(
        sheet.items_for(26, Meal::Breakfast).first().unwrap().name,
        "Methi Poori (3 Pcs standard size)"
    );
    assert_eq!(
        sheet.items_for(3, Meal::Breakfast).first().unwrap().name,
        "Onion Dosa - 2 Pcs Std Size"
    );
    assert_eq!(
        sheet.items_for(17, Meal::Breakfast).first().unwrap().name,
        "Masala Dosa - 2 Pcs Std Size"
    );
    let paneer = sheet
        .items_for(2, Meal::Dinner)
        .into_iter()
        .find(|i| i.name.contains("Paneer"))
        .unwrap();
    assert_eq!(paneer, item("Paneer Butter Masala"));
    assert!(
        sheet
            .instructions
            .first()
            .unwrap()
            .starts_with("Thick curd must be served")
    );
}

/// The November 2026 menu as Kotlin decodes it, also read by the app crate's mess tests.
const NOV_2026_TABLES: &str = include_str!("nov_2026.json");
