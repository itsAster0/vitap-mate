//! The four Academics screens in a real `ScreenHost`, on pages parsed from the `vtop-proto` fixtures and
//! the demo account: every frame is checked whole, and every patch against the differ and the tree it
//! applies to.
use mlua::Result;
use serde::Serialize;
use serde_json::{Value as Json, json};
use vmate_domain::ui_ir::{
    ChartKind, MAX_UI_NODES, NativeSlotKind, Tone, UiAction, UiEvent, UiFrame, UiNode, UiNodeKind,
    UiOp, validate_frame,
};
use vmate_script::ui::{ScreenCtx, ScreenHost, apply_frame, diff_frames};
use vmate_script::{FixedClock, PackSource};
use vtop_proto::dates;
use vtop_proto::parser::{calendar, exam_schedule, grade_history, grades, timetable};

const SEM: &str = "AP2026271";
const DEMO_SEM: &str = "AP2026272";
const NOW: u64 = 1_700_000_000;

fn pack() -> Result<PackSource> {
    let mut pack = PackSource::default();
    for (path, source) in [
        (
            "shared/timetable.luau",
            include_str!("../../../scripts/shared/timetable.luau"),
        ),
        (
            "shared/attendance.luau",
            include_str!("../../../scripts/shared/attendance.luau"),
        ),
        (
            "shared/exams.luau",
            include_str!("../../../scripts/shared/exams.luau"),
        ),
        (
            "shared/gpa.luau",
            include_str!("../../../scripts/shared/gpa.luau"),
        ),
        (
            "screens/timetable.luau",
            include_str!("../../../scripts/screens/timetable.luau"),
        ),
        (
            "screens/exams.luau",
            include_str!("../../../scripts/screens/exams.luau"),
        ),
        (
            "screens/grades.luau",
            include_str!("../../../scripts/screens/grades.luau"),
        ),
        (
            "screens/calendar.luau",
            include_str!("../../../scripts/screens/calendar.luau"),
        ),
    ] {
        pack.insert(path, source)?;
    }
    Ok(pack)
}

fn fixture(name: &str) -> String {
    let root =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../vtop-proto/tests/fixtures");
    std::fs::read_to_string(root.join(format!("{name}.html"))).unwrap()
}

/// A page of the demo account, as the app saves it.
fn demo(name: &str) -> Json {
    let all: Json =
        serde_json::from_str(include_str!("../../../backend/guides/demo.json")).unwrap();
    all["pages"][name].clone()
}

fn to_json(data: impl Serialize) -> Json {
    serde_json::to_value(data).unwrap()
}

fn ready(data: Json) -> Json {
    json!({"status": "ready", "data": data, "updated_at": NOW, "refreshing": false})
}

fn loading() -> Json {
    json!({"status": "loading"})
}

fn failed() -> Json {
    json!({"status": "failed", "message": "VTOP is down"})
}

fn day(date: i64, month: i64, year: i64) -> i32 {
    dates::day_number(date, month, year) as i32
}

/// The screen's context at `minute` of `day`, India time.
fn at(day: i32, minute: i32, semester: &str, pages: &[(&str, Json)]) -> ScreenCtx {
    ScreenCtx {
        semester: Some(semester.into()),
        now_ms: dates::ist_unix_ms(day.into(), minute),
        today: day,
        pages: pages
            .iter()
            .map(|(name, page)| ((*name).to_string(), page.clone()))
            .collect(),
        insights: true,
        ..ScreenCtx::default()
    }
}

fn action(name: &str, arg: Option<&str>) -> UiAction {
    UiAction {
        name: name.into(),
        arg: arg.map(Into::into),
    }
}

fn tap(name: &str, arg: Option<&str>) -> UiEvent {
    UiEvent::Action {
        action: action(name, arg),
    }
}

fn pick(name: &str, id: &str) -> UiEvent {
    UiEvent::Select {
        action: action(name, None),
        id: id.into(),
    }
}

fn number(name: &str, value: i32) -> UiEvent {
    UiEvent::Number {
        action: action(name, None),
        value: value.into(),
    }
}

fn nodes(frame: &UiFrame) -> impl Iterator<Item = &UiNode> {
    frame.ops.iter().filter_map(|op| match op {
        UiOp::Put { node, .. } => Some(node),
        _ => None,
    })
}

fn count(frame: &UiFrame, what: impl Fn(&UiNodeKind) -> bool) -> usize {
    nodes(frame).filter(|node| what(&node.kind)).count()
}

fn keyed<'a>(frame: &'a UiFrame, key: &str) -> Option<&'a UiNode> {
    nodes(frame).find(|node| node.key == key)
}

/// The `selected` of the pager keyed `key`.
fn pager(frame: &UiFrame, key: &str) -> String {
    match &keyed(frame, key).expect("pager").kind {
        UiNodeKind::Pager { selected, .. } => selected.clone(),
        other => panic!("{key} is {other:?}"),
    }
}

fn texts(frame: &UiFrame) -> Vec<&str> {
    nodes(frame)
        .filter_map(|node| match &node.kind {
            UiNodeKind::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

/// The first `on_press` of a section card that sends `name`.
fn card_action(frame: &UiFrame, name: &str) -> UiAction {
    nodes(frame)
        .find_map(|node| match &node.kind {
            UiNodeKind::Panel {
                on_press: Some(press),
                ..
            } if press.name == name => Some(press.clone()),
            UiNodeKind::TimelineRow { block, .. } if block.on_press.name == name => {
                Some(block.on_press.clone())
            }
            UiNodeKind::SectionCard {
                on_press: Some(press),
                ..
            } if press.name == name => Some(press.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no card sends {name}"))
}

fn whole(frame: &UiFrame) {
    validate_frame(frame).unwrap();
    assert_eq!(frame.base_rev, 0);
    let count = nodes(frame).count();
    assert!(count < MAX_UI_NODES, "{count} nodes");
}

/// One screen mounted, and the last whole tree the shell would hold.
struct Screen {
    host: ScreenHost,
    frame: UiFrame,
    ctx: ScreenCtx,
    /// The most nodes any of its trees had.
    most: usize,
}

impl Screen {
    fn mount(path: &str, id: &str, pages: &[&str], ctx: ScreenCtx) -> Result<Self> {
        let mut host = ScreenHost::from_pack(pack()?, FixedClock(ctx.now_ms), None)?;
        let (meta, frame) = host.mount(3, path, &ctx)?;
        assert_eq!(meta.id, id);
        assert_eq!(host.pages()?, pages);
        whole(&frame);
        assert_eq!(host.resync(), frame);
        let most = nodes(&frame).count();
        Ok(Self {
            host,
            frame,
            ctx,
            most,
        })
    }

    /// Takes what the host sent: a patch must be what the differ makes, apply to the last tree, and
    /// give the tree the host holds now.
    fn accept(&mut self, patch: Option<UiFrame>) -> Result<bool> {
        let next = self.host.resync();
        whole(&next);
        let Some(patch) = patch else {
            assert_eq!(next, self.frame);
            return Ok(false);
        };
        validate_frame(&patch).unwrap();
        assert_eq!(patch.base_rev, self.frame.rev);
        assert_eq!(
            patch,
            diff_frames(&self.frame, &next, self.frame.mount_id, next.rev)
        );
        assert_eq!(apply_frame(&self.frame, &patch)?, next);
        self.most = self.most.max(nodes(&next).count());
        self.frame = next;
        Ok(true)
    }

    fn send(&mut self, event: UiEvent) -> Result<bool> {
        let (patch, effects) = self.host.dispatch(event, &self.ctx)?;
        assert!(effects.is_empty(), "{effects:?}");
        self.accept(patch)
    }

    fn set(&mut self, change: impl FnOnce(&mut ScreenCtx)) -> Result<bool> {
        change(&mut self.ctx);
        let patch = self.host.update_ctx(&self.ctx)?;
        self.accept(patch)
    }

    fn page(&mut self, name: &str, page: Json) -> Result<bool> {
        self.set(|ctx| {
            ctx.pages.insert(name.into(), page);
        })
    }

    /// Saved and restored as when the app is closed: the same tree comes back.
    fn restores(&mut self) -> Result<()> {
        let saved = self.host.export_state_json()?;
        let (_, again) = self.host.remount_with_state(&saved, &self.ctx)?;
        whole(&again);
        assert_eq!(again.ops, self.frame.ops);
        self.frame = again;
        Ok(())
    }

    fn has(&self, what: impl Fn(&UiNodeKind) -> bool) -> bool {
        count(&self.frame, what) > 0
    }

    fn picker_above_page(&self) {
        let picker = nodes(&self.frame)
            .any(|node| matches!(node.kind, UiNodeKind::Page { semester: true, .. }));
        assert!(picker);
    }
}

fn countdown(frame: &UiFrame) -> Option<(i64, bool)> {
    nodes(frame).find_map(|node| match node.kind {
        UiNodeKind::Countdown { at_ms, ends, .. } => Some((at_ms, ends)),
        _ => None,
    })
}

// Timetable -------------------------------------------------------------------------------------

fn timetable_page() -> Json {
    ready(to_json(timetable::parse_timetable(
        &fixture("timetable"),
        SEM,
        NOW,
    )))
}

#[test]
fn timetable_from_loading_through_a_day_to_a_class_sheet() -> Result<()> {
    // Monday 10 August 2026, 8:30: the theory class and the lab both started at 8:00.
    let monday = day(10, 8, 2026);
    let mut screen = Screen::mount(
        "screens/timetable",
        "timetable",
        &["timetable", "attendance", "calendar", "exams", "faculty"],
        at(monday, 510, SEM, &[("timetable", loading())]),
    )?;
    assert!(!screen.has(|kind| matches!(kind, UiNodeKind::WeekStrip { .. })));
    assert!(!screen.page("timetable", failed())?);

    assert!(screen.page("timetable", timetable_page())?);
    let days = nodes(&screen.frame)
        .find_map(|node| match &node.kind {
            UiNodeKind::WeekStrip { days, selected, .. } => Some((days.clone(), *selected)),
            _ => None,
        })
        .unwrap();
    assert_eq!(days.1, monday);
    assert_eq!(days.0.len(), 7);
    assert_eq!((days.0[0].day, days.0[0].count), (monday, 3));
    assert_eq!(pager(&screen.frame, "days"), monday.to_string());
    assert_eq!(
        count(&screen.frame, |kind| matches!(
            kind,
            UiNodeKind::Pager { .. }
        )),
        1
    );
    // Today's bar runs with the clock; the countdown is to the end of the class on now.
    assert!(screen.has(|kind| matches!(kind, UiNodeKind::SpanBar { clock: true, .. })));
    assert_eq!(
        countdown(&screen.frame),
        Some((dates::ist_unix_ms(monday.into(), 530), true))
    );
    assert!(screen.has(
        |kind| matches!(kind, UiNodeKind::TimelineRow { block, .. } if block.value == "305" && block.tone == Tone::Lab)
    ));
    assert!(screen.has(
        |kind| matches!(kind, UiNodeKind::Badge { label, chip: true, .. } if label == "Clash")
    ));
    assert!(nodes(&screen.frame).any(|node| {
        node.key == "focus"
            && node
                .frame
                .as_ref()
                .is_some_and(|frame| frame.on_press.is_some())
    }));

    // The class ends: the countdown says so, and the next render, a minute on, counts to the lab's end.
    screen.ctx.now_ms = dates::ist_unix_ms(monday.into(), 535);
    assert!(screen.send(tap("boundary", None))?);
    assert_eq!(
        countdown(&screen.frame),
        Some((dates::ist_unix_ms(monday.into(), 580), true))
    );

    // Tuesday by a tap on the strip, then Wednesday by a swipe, then back to today.
    assert!(screen.send(number("day", monday + 1))?);
    assert_eq!(pager(&screen.frame, "days"), (monday + 1).to_string());
    assert!(
        screen.has(|kind| matches!(kind, UiNodeKind::TimelineGap { icon, label, .. } if icon == "coffee" && label.starts_with("Free until")))
    );
    assert!(screen.send(pick("swipe", &(monday + 2).to_string()))?);
    assert_eq!(pager(&screen.frame, "days"), (monday + 2).to_string());
    assert!(screen.send(tap("today", None))?);
    assert_eq!(pager(&screen.frame, "days"), monday.to_string());

    // A card opens its sheet, which the swipe down closes.
    let open = card_action(&screen.frame, "open");
    assert!(screen.send(UiEvent::Action { action: open })?);
    assert!(screen.has(|kind| matches!(kind, UiNodeKind::FactGrid { .. })));
    assert!(screen.has(|kind| matches!(kind, UiNodeKind::Medallion { tone: Some(_), .. })));
    let sheet = keyed(&screen.frame, "class").unwrap();
    assert!(
        matches!(&sheet.kind, UiNodeKind::Sheet { half_stop: true, on_dismiss, .. } if on_dismiss.name == "close")
    );
    assert!(screen.has(|kind| matches!(kind, UiNodeKind::InfoRow { label: Some(label), .. } if label == "Code and slot")));
    screen.restores()?;
    assert!(screen.send(tap("close", None))?);
    assert!(keyed(&screen.frame, "class").is_none());

    // Another semester starts over on today, with no sheet.
    screen.send(number("day", monday + 3))?;
    screen.set(|ctx| ctx.semester = Some(DEMO_SEM.into()))?;
    assert_eq!(pager(&screen.frame, "days"), monday.to_string());

    assert!(screen.page(
        "timetable",
        ready(json!({"slots": [], "courses": [], "semester_id": SEM, "update_time": NOW}))
    )?);
    assert!(screen.has(
        |kind| matches!(kind, UiNodeKind::EmptyState { title, .. } if title == "No timetable yet")
    ));
    Ok(())
}

#[test]
fn timetable_demo_week_without_insights_and_a_day_off() -> Result<()> {
    // Tuesday 17 November 2026, 10:00, before the first class.
    let tuesday = day(17, 11, 2026);
    let mut ctx = at(
        tuesday,
        600,
        DEMO_SEM,
        &[("timetable", ready(demo("timetable@AP2026272")))],
    );
    ctx.insights = false;
    let mut screen = Screen::mount(
        "screens/timetable",
        "timetable",
        &["timetable", "attendance", "calendar", "exams", "faculty"],
        ctx,
    )?;
    assert_eq!(
        countdown(&screen.frame),
        Some((dates::ist_unix_ms(tuesday.into(), 661), false))
    );
    assert!(!screen.has(
        |kind| matches!(kind, UiNodeKind::Badge { label, chip: true, .. } if label == "Clash")
    ));
    // Monday has no classes in the demo.
    assert!(screen.send(number("day", tuesday - 1))?);
    assert!(
        screen.has(|kind| matches!(kind, UiNodeKind::Text { text, .. } if text == "No classes"))
    );
    // After the last class of the day.
    screen.send(tap("today", None))?;
    screen.set(|ctx| ctx.now_ms = dates::ist_unix_ms(tuesday.into(), 1200))?;
    assert!(
        screen
            .has(|kind| matches!(kind, UiNodeKind::Text { text, .. } if text == "Done\nfor today"))
    );
    assert!(countdown(&screen.frame).is_none());
    Ok(())
}

#[test]
fn timetable_keeps_a_crowded_week_inside_the_node_budget() -> Result<()> {
    let mut slots = Vec::new();
    for weekday in ["MON", "TUE", "WED", "THU", "FRI", "SAT", "SUN"] {
        for hour in 0..24 {
            slots.push(json!({
                "serial": "1", "day": weekday, "slot": format!("S{hour}"), "course_code": format!("C{hour}"),
                "course_type": "TH", "room_no": "101", "block": "AB1", "start_time": format!("{hour:02}:00"),
                "end_time": format!("{hour:02}:50"), "name": "Course", "kind": "Theory", "faculty": "", "credits": "3",
            }));
        }
    }
    let data = json!({"slots": slots, "courses": [], "semester_id": SEM, "update_time": NOW});
    let monday = day(10, 8, 2026);
    let mut screen = Screen::mount(
        "screens/timetable",
        "timetable",
        &["timetable", "attendance", "calendar", "exams", "faculty"],
        at(monday, 600, SEM, &[("timetable", ready(data))]),
    )?;
    screen.send(number("day", monday + 6))?;
    assert!(screen.most < MAX_UI_NODES);
    Ok(())
}

#[test]
fn timetable_parity_enrichment_weekly_mode_and_sheets() -> Result<()> {
    // Tuesday 6 October 2026, 11:15: instructional day with live class & attendance pills.
    let tuesday = day(6, 10, 2026);
    let mut ctx = at(
        tuesday,
        675,
        DEMO_SEM,
        &[
            ("timetable", ready(demo("timetable@AP2026272"))),
            ("attendance", ready(demo("attendance@AP2026272"))),
            ("calendar", ready(demo("academic_calendar@AP2026272"))),
            ("exams", ready(demo("exam_schedule@AP2026272"))),
            ("faculty", ready(demo("faculty_directory"))),
        ],
    );
    ctx.settings.insert("show_skip_advice".into(), true.into());
    let mut screen = Screen::mount(
        "screens/timetable",
        "timetable",
        &["timetable", "attendance", "calendar", "exams", "faculty"],
        ctx,
    )?;

    // Attendance pills appear on Tuesday's meeting classes.
    assert!(screen.has(|kind| matches!(
        kind,
        UiNodeKind::RingLabel { label, .. } if label.contains('%')
    )));

    // Free day (Monday has no classes in demo) shows Week ahead + Attendance watch.
    assert!(screen.send(number("day", tuesday - 1))?);
    assert!(keyed(&screen.frame, "week_ahead").is_some());
    assert!(keyed(&screen.frame, "attendance_watch").is_some());

    // Step to next week, switch to Weekly overview mode, then jump back to Today.
    assert!(screen.send(tap("next_week", None))?);
    assert!(screen.send(pick("mode", "week"))?);
    assert!(
        screen.has(|kind| matches!(kind, UiNodeKind::TimeGrid {columns} if !columns.is_empty()))
    );
    assert!(!screen.has(|kind| matches!(kind, UiNodeKind::WeekStrip { .. })));
    assert!(screen.send(pick("mode", "agenda"))?);
    assert!(screen.send(tap("today", None))?);
    assert_eq!(pager(&screen.frame, "days"), tuesday.to_string());

    // Open a class sheet: shows attendance card, and tapping it emits OpenDetail("attendance").
    let open = card_action(&screen.frame, "open");
    assert!(screen.send(UiEvent::Action { action: open })?);
    assert!(keyed(&screen.frame, "class").is_some());
    let att_press = match &keyed(&screen.frame, "att_card").expect("att_card").kind {
        UiNodeKind::Panel {
            on_press: Some(press),
            ..
        } => press.clone(),
        other => panic!("unexpected att_card: {other:?}"),
    };
    let (patch, effects) = screen
        .host
        .dispatch(UiEvent::Action { action: att_press }, &screen.ctx)?;
    assert!(effects.iter().any(|e| matches!(
        e,
        vmate_domain::ui_ir::HostEffect::OpenDetail { screen, .. } if screen == "attendance"
    )));
    screen.accept(patch)?;

    // Exam day (17 November 2026 = FAT): WeekStrip marks exam days and hero shows the FAT paper.
    let fat_day = day(17, 11, 2026);
    screen.set(|c| {
        c.today = fat_day;
        c.now_ms = dates::ist_unix_ms(fat_day.into(), 600);
    })?;
    assert!(screen.has(|kind| matches!(
        kind,
        UiNodeKind::WeekStrip { days, .. } if days.iter().any(|d| d.day == fat_day && d.marked)
    )));
    assert!(texts(&screen.frame).contains(&"None meet today"));

    assert!(screen.most < MAX_UI_NODES);
    Ok(())
}

// Exams -----------------------------------------------------------------------------------------

fn exams_page() -> Json {
    ready(to_json(exam_schedule::parse_schedule(
        &fixture("exam_schedule"),
        SEM,
        NOW,
    )))
}

fn exam_tabs(frame: &UiFrame) -> Vec<String> {
    nodes(frame)
        .find_map(|node| match &node.kind {
            UiNodeKind::ConnectedChoice { options, .. } => {
                Some(options.iter().map(|option| option.id.clone()).collect())
            }
            _ => None,
        })
        .unwrap()
}

#[test]
fn exams_count_down_switch_tabs_and_fold_written_papers() -> Result<()> {
    // Monday 10 August 2026, 9:20: the first CAT-I paper is at 9:30.
    let monday = day(10, 8, 2026);
    let mut screen = Screen::mount(
        "screens/exams",
        "exams",
        &["exams"],
        at(monday, 560, SEM, &[("exams", loading())]),
    )?;
    screen.picker_above_page();
    assert!(!screen.page("exams", failed())?);
    assert!(screen.page("exams", exams_page())?);
    assert_eq!(exam_tabs(&screen.frame), ["CAT-I", "FAT"]);
    assert_eq!(pager(&screen.frame, "exams"), "CAT-I");
    assert_eq!(
        countdown(&screen.frame),
        Some((dates::ist_unix_ms(monday.into(), 570), false))
    );
    for (label, value) in [
        ("Venue", "AB1-101"),
        ("Seat no.", "14"),
        ("Report by", "9:15 AM"),
    ] {
        assert!(
            screen.has(|kind| matches!(kind, UiNodeKind::StatTile { label: l, value: v, .. } if l == label && v == value)),
            "{label}"
        );
    }
    assert!(screen.has(|kind| matches!(kind, UiNodeKind::Badge { label, tone: Tone::Danger, chip: true, .. } if label == "Today")));
    assert!(screen.has(|kind| matches!(
        kind,
        UiNodeKind::Pips {
            filled: 0,
            total: 2
        }
    )));

    // FAT has no dates yet: its papers are listed apart.
    assert!(screen.send(pick("exam", "FAT"))?);
    assert_eq!(pager(&screen.frame, "exams"), "FAT");
    let undated = keyed(&screen.frame, "undated").unwrap();
    assert!(
        matches!(&undated.kind, UiNodeKind::ListGroup { title: Some(title), .. } if title == "Date not announced")
    );
    assert!(!screen.has(|kind| matches!(kind, UiNodeKind::Pips { .. })));
    assert!(screen.send(pick("swipe", "CAT-I"))?);

    // A day later both are written; one opens on a tap and folds again on another.
    screen.set(|ctx| ctx.now_ms = dates::ist_unix_ms((monday + 1).into(), 900))?;
    assert!(countdown(&screen.frame).is_none());
    assert!(screen.has(|kind| matches!(
        kind,
        UiNodeKind::Pips {
            filled: 2,
            total: 2
        }
    )));
    assert!(!screen.has(|kind| matches!(kind, UiNodeKind::Reveal { open: true })));
    let toggle = card_action(&screen.frame, "toggle");
    assert!(screen.send(UiEvent::Action {
        action: toggle.clone()
    })?);
    assert!(screen.has(|kind| matches!(kind, UiNodeKind::Reveal { open: true })));
    screen.restores()?;
    assert!(screen.send(UiEvent::Action { action: toggle })?);
    assert!(!screen.has(|kind| matches!(kind, UiNodeKind::Reveal { open: true })));

    assert!(screen.page(
        "exams",
        ready(json!({"exams": [], "semester_id": SEM, "update_time": NOW}))
    )?);
    assert!(screen.has(|kind| matches!(kind, UiNodeKind::EmptyState { title, .. } if title == "No exam schedule yet")));
    Ok(())
}

#[test]
fn exams_demo_schedule_and_repeated_rows() -> Result<()> {
    // The demo's FAT starts on Tuesday 17 November 2026 at 10:00.
    let tuesday = day(17, 11, 2026);
    let mut data = demo("exam_schedule@AP2026272");
    // VTOP may list a paper, or a whole exam, twice: keys stay unique.
    let records = data["exams"][0]["records"].as_array_mut().unwrap();
    let copy = records[0].clone();
    records.push(copy.clone());
    records.push(copy);
    let again = data["exams"][0].clone();
    data["exams"].as_array_mut().unwrap().push(again);
    let mut screen = Screen::mount(
        "screens/exams",
        "exams",
        &["exams"],
        at(tuesday, 540, DEMO_SEM, &[("exams", ready(data))]),
    )?;
    let tabs = exam_tabs(&screen.frame);
    assert_eq!(tabs.len(), 4);
    assert!(tabs.contains(&"FAT".to_string()) && tabs.contains(&"FAT.2".to_string()));
    assert_eq!(pager(&screen.frame, "exams"), "FAT");
    assert_eq!(
        countdown(&screen.frame),
        Some((dates::ist_unix_ms(tuesday.into(), 600), false))
    );
    for tab in tabs {
        screen.send(pick("exam", &tab))?;
    }
    screen.set(|ctx| ctx.insights = false)?;
    assert!(!screen.has(|kind| matches!(kind, UiNodeKind::Pips { .. })));
    Ok(())
}

// Grades ----------------------------------------------------------------------------------------

#[test]
fn grades_semester_and_history_from_fixtures() -> Result<()> {
    let today = day(18, 12, 2026);
    let view = to_json(grades::parse_grade_view(&fixture("grade_view"), SEM, NOW));
    let history = to_json(grade_history::parse_grade_history(
        &fixture("grade_history"),
        NOW,
    ));
    let mut screen = Screen::mount(
        "screens/grades",
        "grades",
        &["grades", "grade_history"],
        at(
            today,
            600,
            SEM,
            &[("grades", loading()), ("grade_history", loading())],
        ),
    )?;
    screen.picker_above_page();
    assert_eq!(pager(&screen.frame, "views"), "semester");
    assert_eq!(
        count(&screen.frame, |kind| matches!(
            kind,
            UiNodeKind::Page { .. }
        )),
        2
    );

    // Each view follows its own page: one failing leaves the other.
    assert!(screen.page("grade_history", ready(history))?);
    assert!(!screen.page("grades", failed())?);
    assert!(
        screen
            .has(|kind| matches!(kind, UiNodeKind::Hero { title, .. } if title == "All semesters"))
    );
    assert!(screen.page("grades", ready(view))?);
    // Credits come from History: A in a 4-credit course is all there is to the GPA.
    assert!(
        screen.has(
            |kind| matches!(kind, UiNodeKind::Text { text, roll: true, .. } if text == "8.00")
        )
    );
    assert!(screen.has(|kind| matches!(kind, UiNodeKind::Chart { chart: ChartKind::Stack, points, .. } if points.len() == 2)));
    assert!(
        screen.has(
            |kind| matches!(kind, UiNodeKind::GroupItem { title, .. } if title == "Calculus-I")
        )
    );

    assert!(screen.send(pick("view", "history"))?);
    assert_eq!(pager(&screen.frame, "views"), "history");
    let trend = nodes(&screen.frame)
        .find_map(|node| match &node.kind {
            UiNodeKind::Chart {
                chart: ChartKind::Line,
                points,
                ..
            } => Some(points.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(trend.len(), 2);
    assert_eq!(trend[0].label, "Jan '23");
    assert!(
        screen.has(
            |kind| matches!(kind, UiNodeKind::Text { text, roll: true, .. } if text == "9.12")
        )
    );

    // A grade narrows the list; a second tap on it shows all again.
    assert!(screen.send(tap("filter", Some("A")))?);
    assert!(screen.has(|kind| matches!(kind, UiNodeKind::ChoiceChip { label, selected: true, .. } if label.starts_with('A'))));
    assert!(!screen.has(
        |kind| matches!(kind, UiNodeKind::GroupItem { title, .. } if title == "Problem Solving")
    ));
    screen.restores()?;
    assert!(screen.send(tap("filter", Some("A")))?);
    assert!(screen.has(
        |kind| matches!(kind, UiNodeKind::GroupItem { title, .. } if title == "Problem Solving")
    ));

    // Without Insights only VTOP's own figures.
    screen.set(|ctx| ctx.insights = false)?;
    assert!(!screen.has(|kind| matches!(
        kind,
        UiNodeKind::Chart {
            chart: ChartKind::Line,
            ..
        }
    )));
    assert!(screen.has(|kind| matches!(
        kind,
        UiNodeKind::NativeSlot {
            slot: NativeSlotKind::InsightsHint,
            ..
        }
    )));
    assert!(screen.send(pick("swipe", "semester"))?);
    assert!(
        !screen
            .has(|kind| matches!(kind, UiNodeKind::Hero { title, .. } if title == "This semester"))
    );

    assert!(screen.page(
        "grades",
        ready(json!({"courses": [], "semesters": [], "semester_id": SEM, "update_time": NOW}))
    )?);
    assert!(screen.has(|kind| matches!(kind, UiNodeKind::EmptyState { title, .. } if title == "No grades for this semester")));
    Ok(())
}

#[test]
fn grades_demo_history_opens_a_course_with_parts() -> Result<()> {
    let today = day(18, 12, 2026);
    let mut screen = Screen::mount(
        "screens/grades",
        "grades",
        &["grades", "grade_history"],
        at(
            today,
            600,
            DEMO_SEM,
            &[
                ("grades", ready(demo("grades@AP2026272"))),
                ("grade_history", ready(demo("grade_history"))),
            ],
        ),
    )?;
    assert!(screen.send(pick("swipe", "history"))?);
    let trend = count(
        &screen.frame,
        |kind| matches!(kind, UiNodeKind::Chart { chart: ChartKind::Line, points, .. } if points.len() == 5),
    );
    assert_eq!(trend, 1);
    // CHY1008's theory and lab parts are below it once it is open.
    let press = nodes(&screen.frame)
        .find_map(|node| match &node.kind {
            UiNodeKind::GroupItem {
                on_press: Some(press),
                ..
            } if node.key == "CHY1008" => Some(press.clone()),
            _ => None,
        })
        .unwrap();
    assert!(screen.send(UiEvent::Action {
        action: press.clone()
    })?);
    assert!(texts(&screen.frame).contains(&"Lab component"));
    assert!(screen.send(UiEvent::Action { action: press })?);
    assert!(!texts(&screen.frame).contains(&"Lab component"));
    Ok(())
}

// Calendar --------------------------------------------------------------------------------------

fn month_grid(frame: &UiFrame, first: i32) -> &UiNode {
    keyed(frame, &first.to_string()).expect("month")
}

#[test]
fn calendar_month_days_and_the_tapped_day() -> Result<()> {
    let entries = calendar::parse_calendar_month(&fixture("calendar_month"), "01-OCT-2026");
    let data = json!({"entries": entries, "semester_id": SEM, "update_time": NOW});
    let october = day(1, 10, 2026);
    let mut screen = Screen::mount(
        "screens/calendar",
        "calendar",
        &["academic_calendar"],
        at(october, 600, SEM, &[("academic_calendar", loading())]),
    )?;
    screen.picker_above_page();
    assert!(screen.has(
        |kind| matches!(kind, UiNodeKind::Page { page: Some(page), .. } if page == "calendar")
    ));
    assert!(!screen.page("academic_calendar", failed())?);
    assert!(screen.page("academic_calendar", ready(data))?);

    let UiNodeKind::MonthGrid {
        first,
        cells,
        selected,
        ..
    } = &month_grid(&screen.frame, october).kind
    else {
        panic!("not a month grid")
    };
    assert_eq!((*first, *selected), (october, None));
    let tone = |date: i64| {
        cells
            .iter()
            .find(|cell| cell.day == day(date, 10, 2026))
            .unwrap()
            .tone
    };
    assert_eq!(tone(1), Some(Tone::Danger));
    assert_eq!(tone(2), Some(Tone::Success));
    assert_eq!(tone(6), None);
    assert_eq!(tone(12), Some(Tone::Neutral));
    assert_eq!(tone(31), Some(Tone::Warning));
    // The exam days around Gandhi Jayanti are one row, as are the days off from 18 to 20 October.
    let events: Vec<&str> = nodes(&screen.frame)
        .filter_map(|node| match &node.kind {
            UiNodeKind::GroupItem { title, .. } => Some(title.as_str()),
            _ => None,
        })
        .collect();
    assert!(events.contains(&"CAT-II") && events.contains(&"3 days off"));
    assert!(screen.has(|kind| matches!(kind, UiNodeKind::StatTile { label, .. } if label.starts_with("Next holiday"))));

    // A tapped day shows what VTOP lists on it; a second tap puts it away.
    assert!(screen.send(number("day", october + 1))?);
    assert!(screen.has(|kind| matches!(kind, UiNodeKind::Callout { title: Some(title), tone: Tone::Success, .. } if title == "Holiday")));
    assert!(screen.has(
        |kind| matches!(kind, UiNodeKind::Badge { label, chip: true, .. } if label == "Tomorrow")
    ));
    screen.restores()?;
    assert!(screen.send(number("day", october + 1))?);
    assert!(!screen.has(|kind| matches!(kind, UiNodeKind::Callout { .. })));

    assert!(screen.page(
        "academic_calendar",
        ready(json!({"entries": [], "semester_id": SEM, "update_time": NOW}))
    )?);
    assert!(screen.has(
        |kind| matches!(kind, UiNodeKind::EmptyState { title, .. } if title == "No calendar yet")
    ));
    Ok(())
}

#[test]
fn calendar_demo_semester_steps_between_months() -> Result<()> {
    // The demo runs from July to December 2026; today is in November.
    let today = day(18, 11, 2026);
    let november = day(1, 11, 2026);
    let mut screen = Screen::mount(
        "screens/calendar",
        "calendar",
        &["academic_calendar"],
        at(
            today,
            600,
            DEMO_SEM,
            &[(
                "academic_calendar",
                ready(demo("academic_calendar@AP2026272")),
            )],
        ),
    )?;
    assert_eq!(pager(&screen.frame, "months"), november.to_string());
    assert_eq!(
        count(&screen.frame, |kind| matches!(
            kind,
            UiNodeKind::MonthGrid { .. }
        )),
        6
    );
    let step = |frame: &UiFrame, label: &str| {
        nodes(frame)
            .find_map(|node| match &node.kind {
                UiNodeKind::IconButton {
                    label: l,
                    on_press,
                    disabled,
                    ..
                } if l == label => Some((on_press.clone(), *disabled)),
                _ => None,
            })
            .unwrap()
    };
    let (next, disabled) = step(&screen.frame, "Next month");
    assert!(!disabled);
    assert!(screen.send(UiEvent::Action { action: next })?);
    assert_eq!(pager(&screen.frame, "months"), day(1, 12, 2026).to_string());
    assert!(step(&screen.frame, "Next month").1);
    assert!(screen.send(pick("swipe", &day(1, 7, 2026).to_string()))?);
    assert!(step(&screen.frame, "Previous month").1);
    assert!(texts(&screen.frame).contains(&"July 2026"));
    // A day picked in July is not marked on another month's grid.
    screen.send(number("day", day(14, 7, 2026)))?;
    screen.send(tap("month", Some(&november.to_string())))?;
    assert!(matches!(
        month_grid(&screen.frame, november).kind,
        UiNodeKind::MonthGrid { selected: None, .. }
    ));
    assert!(!screen.has(|kind| matches!(kind, UiNodeKind::Callout { .. })));
    // Another semester opens on today's month again.
    screen.set(|ctx| ctx.semester = Some(SEM.into()))?;
    assert_eq!(pager(&screen.frame, "months"), november.to_string());
    screen.set(|ctx| ctx.insights = false)?;
    assert!(!screen.has(|kind| matches!(kind, UiNodeKind::StatTile { .. })));
    Ok(())
}
