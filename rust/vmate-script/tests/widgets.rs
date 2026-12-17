//! Exercise the same JSON boundary used by cached widget and live card views.

use mlua::{Function, Result};
use serde_json::{Value, json};
use vmate_domain::pages::mess_menu::default_meal_windows;
use vmate_domain::ui_ir;
use vmate_domain::widget_ir::{
    self, LiveCardView, WidgetSnapshot, validate_live_card, validate_widget_snapshot,
};
use vmate_script::{Capabilities, FixedClock, PackSource, Vm, VmProfile};
use vtop_proto::dates::{day_number, ist_unix_ms};

const ATTENDANCE: &str = include_str!("../../vtop-proto/tests/fixtures/attendance.expected.json");
const TIMETABLE: &str = include_str!("../../vtop-proto/tests/fixtures/timetable.expected.json");
const EXAMS: &str = include_str!("../../vtop-proto/tests/fixtures/exam_schedule.expected.json");

fn monday() -> i64 {
    day_number(10, 8, 2026)
}

fn worker() -> Result<Vm> {
    let mut pack = PackSource::default();
    for (name, source) in [
        (
            "shared/attendance.luau",
            include_str!("../../../scripts/shared/attendance.luau"),
        ),
        (
            "shared/timetable.luau",
            include_str!("../../../scripts/shared/timetable.luau"),
        ),
        (
            "shared/exams.luau",
            include_str!("../../../scripts/shared/exams.luau"),
        ),
        (
            "shared/widgets.luau",
            include_str!("../../../scripts/shared/widgets.luau"),
        ),
    ] {
        pack.insert(name, source)?;
    }
    Vm::new(
        VmProfile::Worker,
        FixedClock(0),
        Capabilities::default(),
        pack,
    )
}

fn render(
    vm: &Vm,
    route: &str,
    raw: &str,
    day: i64,
    minute: i32,
    size: &str,
) -> Result<WidgetSnapshot> {
    let run: Function = vm.eval_source(r#"
        local widgets = import("shared/widgets")
        return function(route, raw, day, minute, size)
            local data = json.decode(raw)
            local draw = widgets[route .. "_widget"]
            if route == "attendance" then return json.encode(draw(data, size)) end
            if route == "exams" then return json.encode(draw(data, time.ist_unix_ms(day, minute), size)) end
            return json.encode(draw(data, day, minute, size))
        end
    "#)?;
    let wire: String = run.call((route, raw, day, minute, size))?;
    let view: WidgetSnapshot = serde_json::from_str(&wire).unwrap();
    validate_widget_snapshot(&view).unwrap();
    assert_eq!(view.route.as_deref(), Some(route));
    assert!(
        view.next_ms
            .is_none_or(|ms| ms > ist_unix_ms(day, minute) as f64)
    );
    Ok(view)
}

#[test]
fn attendance_respects_insights_and_prioritizes_debarred_courses() -> Result<()> {
    let vm = worker()?;
    let raw = render(&vm, "attendance", ATTENDANCE, monday(), 0, "short")?;
    assert_eq!(raw.rows.len(), 1);
    assert_eq!(raw.value.as_deref(), Some("90%"));
    assert_eq!(
        raw.rows[0].supporting.as_deref(),
        Some("28/31 · CSE2001 · Theory")
    );

    let mut data: Value = serde_json::from_str(ATTENDANCE).unwrap();
    data["calculated_insights"] = json!(true);
    data["records"][1]["debar_status"] = json!("CAT-II: Debarred");
    data["records"][2]["classes_attended"] = json!("7");
    data["records"][2]["attendance_percentage"] = json!("70%");
    for (size, count) in [("short", 1), ("tall", 3)] {
        let view = render(&vm, "attendance", &data.to_string(), monday(), 0, size)?;
        assert_eq!(view.rows.len(), count);
        assert_eq!(view.value.as_deref(), Some("79%"));
        assert_eq!(view.rows[0].tone, ui_ir::Tone::Danger);
        assert_eq!(
            view.rows[0].supporting.as_deref(),
            Some("Debarred · CSE2001 · Lab")
        );
        if size == "tall" {
            assert_eq!(
                view.rows[1].supporting.as_deref(),
                Some("Attend 2 · HUM1001 · Theory")
            );
        }
    }
    Ok(())
}

#[test]
fn timetable_focus_survives_short_layout_and_day_rollover() -> Result<()> {
    let vm = worker()?;
    let day = monday() + 1;
    for (size, count) in [("short", 1), ("tall", 2)] {
        let view = render(&vm, "timetable", TIMETABLE, day, 530, size)?;
        assert_eq!(view.title, "Next");
        assert_eq!(view.rows.len(), count);
        let row = &view.rows[count - 1];
        assert_eq!(row.title, "Data Structures");
        assert_eq!(row.tone, ui_ir::Tone::Accent);
        assert_eq!(row.supporting.as_deref(), Some("107"));
        assert_eq!(view.next_ms, Some(ist_unix_ms(day, 600) as f64));
    }
    let live = render(&vm, "timetable", TIMETABLE, monday(), 530, "short")?;
    assert_eq!(live.title, "Now");
    assert_eq!(live.rows[0].at.as_deref(), Some("8:00 AM – 9:40 AM"));
    let later = render(&vm, "timetable", TIMETABLE, monday(), 590, "short")?;
    assert_eq!(later.title, "Tomorrow");
    assert_eq!(later.next_ms, Some(ist_unix_ms(day, 0) as f64));
    Ok(())
}

#[test]
fn live_progress_covers_first_lead_class_and_gap_then_stops() -> Result<()> {
    let vm = worker()?;
    let run: Function = vm.eval_source(
        r#"
        local widgets = import("shared/widgets")
        return function(raw, day, minute)
            return json.encode(widgets.live_card(json.decode(raw), day, minute))
        end
    "#,
    )?;
    let day = monday() + 1;
    for minute in [449, 650] {
        assert_eq!(run.call::<String>((TIMETABLE, day, minute))?, "null");
    }
    for (minute, from, to, title) in [
        (450, 450, 480, "Next: Calculus-I"),
        (480, 480, 530, "Calculus-I"),
        (530, 530, 600, "Next: Data Structures"),
        (600, 600, 650, "Data Structures"),
    ] {
        let wire: String = run.call((TIMETABLE, day, minute))?;
        let card: LiveCardView = serde_json::from_str(&wire).unwrap();
        validate_live_card(&card).unwrap();
        assert_eq!(card.title, title);
        assert_eq!(card.route.as_deref(), Some("timetable"));
        assert_eq!(card.from_ms, ist_unix_ms(day, from) as f64);
        assert_eq!(card.to_ms, ist_unix_ms(day, to) as f64);
        if minute == 480 {
            assert!(card.text.contains("210"));
            assert!(card.text.contains("then Data Structures at 10:00 AM"));
        }
    }
    Ok(())
}

#[test]
fn exams_keep_the_current_paper_until_it_ends_and_skip_undated_ones() -> Result<()> {
    let vm = worker()?;
    for (size, count) in [("short", 1), ("tall", 2)] {
        let view = render(&vm, "exams", EXAMS, monday(), 600, size)?;
        assert_eq!(view.rows.len(), count);
        assert_eq!(view.title, "CAT-I today");
        assert_eq!(
            view.rows[0].supporting.as_deref(),
            Some("CAT-I · AB1-101 · Row 2")
        );
        assert_eq!(view.rows[0].at.as_deref(), Some("Mon 10 Aug · 9:30 AM"));
        assert_eq!(view.next_ms, Some(ist_unix_ms(monday(), 660) as f64));
    }
    let later = render(&vm, "exams", EXAMS, monday(), 660, "tall")?;
    assert_eq!(later.title, "CAT-I tomorrow");
    assert_eq!(later.value.as_deref(), Some("Calculus-I"));
    assert_eq!(later.rows.len(), 1);
    Ok(())
}

#[test]
fn mess_uses_selected_windows_and_rolls_to_tomorrows_breakfast() -> Result<()> {
    let vm = worker()?;
    let mut windows = default_meal_windows();
    windows[1].start = 730;
    let menu = json!({"year":2026, "month":8, "windows":windows, "days":[
        {"day":10,"breakfast":["Idli"],"lunch":["Jeera Rice","Dal"],"snacks":["Tea"],"dinner":["Chapati"]},
        {"day":11,"breakfast":["Dosa"],"lunch":[],"snacks":[],"dinner":[]}
    ]}).to_string();
    for (size, count) in [("short", 1), ("tall", 4)] {
        let view = render(&vm, "mess", &menu, monday(), 730, size)?;
        assert_eq!(view.title, "Now");
        assert_eq!(view.rows.len(), count);
        let meal = view
            .rows
            .iter()
            .find(|r| r.tone == ui_ir::Tone::Accent)
            .unwrap();
        assert_eq!(meal.title, "Lunch");
        assert_eq!(meal.supporting.as_deref(), Some("Jeera Rice, Dal"));
        assert_eq!(view.next_ms, Some(ist_unix_ms(monday(), 840) as f64));
    }
    let next = render(&vm, "mess", &menu, monday(), 1260, "short")?;
    assert_eq!(next.title, "Tomorrow");
    assert_eq!(next.rows[0].supporting.as_deref(), Some("Dosa"));
    Ok(())
}

#[test]
fn empty_views_and_oversized_utf8_lists_stay_cacheable() -> Result<()> {
    let vm = worker()?;
    for (route, raw) in [
        ("attendance", r#"{"records":[]}"#),
        ("exams", r#"{"exams":[]}"#),
        ("timetable", r#"{"slots":[]}"#),
        ("mess", r#"{"days":[],"windows":[]}"#),
    ] {
        for size in ["short", "tall"] {
            let view = render(&vm, route, raw, monday(), 600, size)?;
            assert!(view.rows.is_empty());
            assert!(view.empty.is_some());
        }
    }
    let mut record = serde_json::from_str::<Value>(ATTENDANCE).unwrap()["records"][0].clone();
    record["course_name"] = json!("文".repeat(100));
    let data = json!({"records":vec![record; 65]});
    let view = render(&vm, "attendance", &data.to_string(), monday(), 600, "tall")?;
    assert_eq!(view.rows.len(), widget_ir::MAX_WIDGET_ROWS);
    assert!(view.rows[0].title.ends_with('…'));
    Ok(())
}
