//! Check the saved JSON as well as typed deserialization, since serde can ignore extra fields.
use std::fs;
use std::path::Path;

use mlua::Result;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use vmate_script::protocol::*;
use vmate_script::{Capabilities, FixedClock, PackSource, ScriptLogSink, Vm, VmProfile};
use vtop_proto::parser::{calendar, exam_schedule, grade_history, grades, timetable};
use vtop_proto::spec::{self, PageSpec};
use vtop_proto::types::{
    AcademicCalendarData, ExamScheduleData, GradeHistoryData, GradeViewData, TimetableData,
};

const SEM: &str = "AP2026271";
const NOW: u64 = 1_700_000_000;
const TIMETABLE: &str = include_str!("../../../scripts/vtop/timetable.luau");
const EXAMS: &str = include_str!("../../../scripts/vtop/exams.luau");
const GRADES: &str = include_str!("../../../scripts/vtop/grades.luau");
const HISTORY: &str = include_str!("../../../scripts/vtop/grade_history.luau");
const CALENDAR: &str = include_str!("../../../scripts/vtop/calendar.luau");

struct NoLogs;
impl ScriptLogSink for NoLogs {
    fn log(&self, _: tracing::Level, _: &str, _: &Value) {
        panic!("unexpected log from academics script");
    }
}

fn vm() -> Result<Vm> {
    let mut pack = PackSource::default();
    for (path, source) in [
        (
            "shared/timetable.luau",
            include_str!("../../../scripts/shared/timetable.luau"),
        ),
        (
            "shared/exams.luau",
            include_str!("../../../scripts/shared/exams.luau"),
        ),
        (
            "shared/gpa.luau",
            include_str!("../../../scripts/shared/gpa.luau"),
        ),
    ] {
        pack.insert(path, source)?;
    }
    Vm::with_setup(
        VmProfile::Worker,
        FixedClock(NOW as i64 * 1000),
        Capabilities::default(),
        pack,
        NoLogs,
        |lua| install_protocol_globals(lua, false),
    )
}

fn page(source: &str) -> Result<VtopPageMachine> {
    VtopPageMachine::new(
        vm()?,
        source,
        (source != HISTORY).then_some(SEM),
        &Args::new(),
        "token".into(),
        "student".into(),
    )
}

fn fixture(name: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../vtop-proto/tests/fixtures");
    fs::read_to_string(root.join(format!("{name}.html"))).unwrap()
}

fn check<T: Serialize + DeserializeOwned>(
    machine: &VtopPageMachine,
    spec: &PageSpec<T>,
    raw: &RawPayload,
    expected: T,
) -> Result<()> {
    assert_eq!(machine.meta.name, spec.name);
    assert_eq!(machine.meta.args, spec.args);
    let actual = machine.parse_raw(raw, &Args::new())?;
    let parsed: T = serde_json::from_value(actual.clone()).unwrap();
    let reference = serde_json::to_value(&expected).unwrap();
    assert_eq!(actual, reference, "wire format for {}", spec.name);
    assert_eq!(serde_json::to_value(parsed).unwrap(), reference);
    assert_eq!(machine.is_empty(&actual)?, (spec.is_empty)(&expected));
    assert!(machine.diff(&actual, &actual)?.is_empty());
    Ok(())
}

fn single<T: Serialize + DeserializeOwned>(
    source: &str,
    spec: &PageSpec<T>,
    name: &str,
    parse: impl Fn(&str) -> T,
) -> Result<()> {
    let machine = page(source)?;
    assert_eq!(machine.meta.any_semester, source == HISTORY);
    for html in [
        fixture(name),
        fixture(&format!("trimmed/{name}")),
        String::new(),
        "<table><tr><td>".into(),
    ] {
        let expected = parse(&html);
        check(&machine, spec, &RawPayload::Single(html), expected)?;
    }
    Ok(())
}

#[test]
fn timetable_parity() -> Result<()> {
    single::<TimetableData>(TIMETABLE, &spec::TIMETABLE, "timetable", |html| {
        timetable::parse_timetable(html, SEM, NOW)
    })
}

#[test]
fn exam_schedule_parity() -> Result<()> {
    single::<ExamScheduleData>(EXAMS, &spec::EXAM_SCHEDULE, "exam_schedule", |html| {
        exam_schedule::parse_schedule(html, SEM, NOW)
    })
}

#[test]
fn grades_parity() -> Result<()> {
    single::<GradeViewData>(GRADES, &spec::GRADES, "grade_view", |html| {
        grades::parse_grade_view(html, SEM, NOW)
    })
}

#[test]
fn history_parity() -> Result<()> {
    single::<GradeHistoryData>(HISTORY, &spec::GRADE_HISTORY, "grade_history", |html| {
        grade_history::parse_grade_history(html, NOW)
    })
}

fn response(body: &str) -> HttpResponse {
    HttpResponse {
        status: 200,
        url: String::new(),
        location: None,
        body: body.into(),
    }
}

#[test]
fn calendar_parity() -> Result<()> {
    for prefix in ["", "trimmed/"] {
        let preview = fixture(&format!("{prefix}calendar_months"));
        let october = fixture(&format!("{prefix}calendar_month"));
        let months = calendar::parse_calendar_months(&preview);
        assert_eq!(months.len(), 6);
        let mut machine = page(CALENDAR)?;
        assert!(
            matches!(machine.start()?, PageStep::Request(ScriptHttpRequest::Post { path, .. }) if path == "/vtop/getDateForSemesterPreview")
        );
        let mut step = machine.resume(response(&preview))?;
        let mut pages = vec![preview];
        for date in months {
            let PageStep::Request(ScriptHttpRequest::Post {
                path,
                form,
                multipart: false,
            }) = step
            else {
                panic!("missing month request")
            };
            assert_eq!(path, "/vtop/processViewCalendar");
            assert_eq!(form[1], ("calDate".into(), date.clone()));
            assert_eq!(form[3], ("classGroupId".into(), "COMB".into()));
            let body = if date == "01-OCT-2026" {
                october.as_str()
            } else {
                ""
            };
            step = machine.resume(response(body))?;
            pages.push(body.into());
        }
        let raw = RawPayload::Multi(pages);
        assert_eq!(step, PageStep::Done(raw));
        let PageStep::Done(raw) = step else {
            unreachable!()
        };
        let entries = calendar::parse_calendar_month(&october, "01-OCT-2026");
        assert_eq!(entries.len(), 31);
        check(
            &machine,
            &spec::ACADEMIC_CALENDAR,
            &raw,
            AcademicCalendarData {
                entries,
                semester_id: SEM.into(),
                update_time: NOW,
            },
        )?;
        check(
            &machine,
            &spec::ACADEMIC_CALENDAR,
            &RawPayload::Multi(vec![String::new()]),
            AcademicCalendarData {
                entries: vec![],
                semester_id: SEM.into(),
                update_time: NOW,
            },
        )?;
    }
    Ok(())
}

fn parsed(source: &str, name: &str) -> Result<Value> {
    page(source)?.parse_raw(&RawPayload::Single(fixture(name)), &Args::new())
}

#[test]
fn weekly_slots_focus_spans_gaps_and_course_totals() -> Result<()> {
    let vm = vm()?;
    let test: mlua::Function = vm.eval_source(
        r#"
        local t = import("shared/timetable")
        return function(raw)
            local data = json.decode(raw)
            local all = t.slots(data)
            assert(#all == 5 and all[2].slot == "L1+L2" and all[2]["end"] == 580)
            assert(all[2].credits == 1 and all[2].faculty == "Dr. Lab Faculty")
            local mon = time.day_number(10, 8, 2026)
            local live, nextClass = t.live_next(all, mon, 530)
            assert(live.slot.key == "CSE2001.lab" and nextClass.slot.start == 540)
            local current, following = t.live_next(all, mon + 1, 650)
            assert(not current and following.day == mon + 7 and following.slot.start == 480)
            local monday = t.weekday_slots(all, 1)
            local bar = t.day_bar(monday, true)
            assert(bar.from == 480 and bar.to == 590 and bar.clock and bar.spans[2].tone == "lab")
            assert(#t.free_gaps(monday) == 0 and t.day_bar({}) == nil)
            local gaps = t.free_gaps(t.weekday_slots(all, 2))
            assert(#gaps == 1 and gaps[1].from == 530 and gaps[1].minutes == 70)
            local courses = t.courses(data, all)
            assert(#courses == 2 and courses[1].credits == 4 and courses[1].sessions == 3)
            assert(courses[2].minutes == 100 and t.minutes("12:00 AM") == 0)
        end
    "#,
    )?;
    test.call(parsed(TIMETABLE, "timetable")?.to_string())
}

#[test]
fn exam_order_countdown_and_seats() -> Result<()> {
    let vm = vm()?;
    let test: mlua::Function = vm.eval_source(
        r#"
        local e = import("shared/exams")
        return function(raw)
            local data = json.decode(raw)
            data.exams[1], data.exams[2] = data.exams[2], data.exams[1]
            local today = time.day_number(10, 8, 2026)
            local groups, opens = e.groups(data, today, 569)
            assert(opens == 1 and groups[1].name == "CAT-I" and groups[2].name == "FAT")
            local a, b = groups[1].papers[1], groups[1].papers[2]
            assert(a.start == 570 and a["end"] == 660 and a.reporting == 555)
            assert(a.target_ms == time.ist_unix_ms(today, 570) and not a.done)
            assert(a.tone == "danger" and a.status == "Today" and a.venue == "AB1-101")
            assert(b.start == 840 and b.status == "Tomorrow" and b.tone == "warning")
            assert(e.seat("r6c3") == "R6 · C3" and a.seat == "Row 2" and a.seat_no == "14")
            local pending = groups[2].papers[1]
            assert(not pending.day and not pending.target_ms and not pending.venue)
            local later, active = e.groups(data, today + 1, 840)
            assert(active == 2 and later[1].papers[2].done)
            assert(not e.history_day("31-Feb-2026") and e.history_day("10-08-2026") == today)
        end
    "#,
    )?;
    test.call(parsed(EXAMS, "exam_schedule")?.to_string())
}

#[test]
fn credit_weighted_grades_history_and_trend() -> Result<()> {
    let vm = vm()?;
    let test: mlua::Function = vm.eval_source(
        r#"
        local g = import("shared/gpa")
        return function(raw, view)
            local data = json.decode(raw)
            local h = g.history_summary(data)
            assert(h.cgpa == 9.12 and h.calculated_cgpa == 9.5)
            assert(h.credits_registered == 10 and h.credits_earned == 10)
            assert(h.mix[3].grade == "F" and h.counts[3].grade == "P")
            assert(#h.trend == 2 and h.trend[1].label == "Jan '23" and h.trend[2].value == 9)
            local s = g.semester_summary(json.decode(view).courses, data)
            assert(s.gpa == 8 and s.credits == 4 and not s.course_credits[1])
            assert(g.projected_cgpa(9, 12, s) == 8.75)
            assert(g.grade_points(" f ") == 0 and not g.grade_points("P"))
            local rows = {
                {course_code="X", credits="1,5 credits", grade="S"},
                {course_code="Y", credits="1.5", grade="N"},
                {course_code="Z", credits="3", grade="P"},
            }
            local semester = g.semester_summary(rows)
            assert(semester.gpa == 5 and semester.credits == 3 and semester.credits_earned == 4.5)
            assert(g.sessions(rows)[1].gpa == 10 and not g.semester_summary({}).gpa)
        end
    "#,
    )?;
    test.call((
        parsed(HISTORY, "grade_history")?.to_string(),
        parsed(GRADES, "grade_view")?.to_string(),
    ))
}

#[test]
fn timetable_diffs_group_room_moves_and_ignore_layout_noise() -> Result<()> {
    let machine = page(TIMETABLE)?;
    let before = parsed(TIMETABLE, "timetable")?;
    let mut after = before.clone();
    after["slots"][0]["block"] = json!("ab-1");
    after["slots"][0]["faculty"] = json!("dr. TEST  faculty - SCOPE");
    assert!(machine.diff(&before, &after)?.is_empty());
    for index in [2, 3] {
        after["slots"][index]["room_no"] = json!("307");
    }
    let changes = machine.diff(&before, &after)?;
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].course_key.as_deref(), Some("CSE2001.lab"));
    let delta = changes[0].delta.as_ref().unwrap();
    assert_eq!(delta.label.as_deref(), Some("MON 08:00, MON 08:51"));
    assert_eq!(delta.after, "AB1 ALL 307");
    assert_eq!(delta.tone, ScriptChangeTone::Warning);
    assert!(machine.diff(&before, &json!({"slots":[]}))?.is_empty());
    Ok(())
}

#[test]
fn exam_diffs_distinguish_rescheduling_and_rotation() -> Result<()> {
    let machine = page(EXAMS)?;
    let mut before = parsed(EXAMS, "exam_schedule")?;
    before["exams"][0]["records"][0]["exam_date"] = json!("16-Nov-2023");
    let mut after = before.clone();
    after["exams"][0]["records"][0]["venue"] = json!("AB 1 101");
    assert!(machine.diff(&before, &after)?.is_empty());
    after["exams"][0]["records"][0]["exam_date"] = json!("19-Nov-2023");
    let changes = machine.diff(&before, &after)?;
    assert_eq!(changes.len(), 1);
    assert!(changes[0].urgent);
    assert_eq!(
        changes[0].delta.as_ref().unwrap().after,
        "19 Nov · 09:30 AM - 11:00 AM"
    );
    after["exams"][0]["records"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    let removed = machine.diff(&before, &after)?;
    assert!(removed[0].urgent);
    assert_eq!(removed[0].body, "CAT1 removed");
    assert!(machine.diff(&before, &json!({"exams":[]}))?.is_empty());
    assert_eq!(machine.diff(&json!({"exams":[]}), &before)?.len(), 3);
    Ok(())
}

#[test]
fn only_semester_grade_changes_notify() -> Result<()> {
    let machine = page(GRADES)?;
    let before = parsed(GRADES, "grade_view")?;
    let mut after = before.clone();
    after["courses"][0]["grade"] = json!(" f ");
    after["courses"][1]["grade"] = json!("A");
    let changes = machine.diff(&before, &after)?;
    assert_eq!(changes.len(), 2);
    assert!(changes[0].urgent);
    assert_eq!(changes[0].body, "Grade changed · A → F");
    assert_eq!(
        changes[0].delta.as_ref().unwrap().tone,
        ScriptChangeTone::Danger
    );
    assert_eq!(
        changes[1].delta.as_ref().unwrap().tone,
        ScriptChangeTone::Positive
    );
    let history = parsed(HISTORY, "grade_history")?;
    assert!(
        page(HISTORY)?
            .diff(&json!({"records":[]}), &history)?
            .is_empty()
    );
    Ok(())
}

#[test]
fn calendar_diffs_ignore_past_days_duplicates_and_empty_responses() -> Result<()> {
    let machine = page(CALENDAR)?;
    let before = json!({"entries":[
        {"date":"2020-01-01","kind":"Holiday","note":""},
        {"date":"2026-10-01","kind":"Instructional Day","note":""}
    ]});
    let after = json!({"entries":[
        {"date":"2026-10-01","kind":"Holiday","note":"Break"},
        {"date":"2026-10-01","kind":"holiday","note":"break"}
    ]});
    let changes = machine.diff(&before, &after)?;
    assert_eq!(changes.len(), 1);
    let delta = changes[0].delta.as_ref().unwrap();
    assert_eq!(delta.label.as_deref(), Some("Thu 1 Oct"));
    assert_eq!(delta.after, "Holiday (Break)");
    assert_eq!(delta.tone, ScriptChangeTone::Positive);
    assert!(machine.diff(&after, &json!({"entries":[]}))?.is_empty());
    Ok(())
}

#[test]
fn single_page_requests_and_raw_responses() -> Result<()> {
    let semester_form = [
        ("authorizedID", "student"),
        ("semesterSubId", SEM),
        ("_csrf", "token"),
    ];
    let menu = [
        ("verifyMenu", "true"),
        ("authorizedID", "student"),
        ("_csrf", "token"),
        ("nocache", "@(new Date().getTime())"),
    ];
    let timetable = [
        ("_csrf", "token"),
        ("semesterSubId", SEM),
        ("authorizedID", "student"),
    ];
    for (source, path, form, multipart) in [
        (
            TIMETABLE,
            "/vtop/processViewTimeTable",
            timetable.as_slice(),
            false,
        ),
        (
            EXAMS,
            "/vtop/examinations/doSearchExamScheduleForStudent",
            &semester_form,
            true,
        ),
        (
            GRADES,
            "/vtop/examinations/examGradeView/doStudentGradeView",
            &semester_form,
            true,
        ),
        (
            HISTORY,
            "/vtop/examinations/examGradeView/StudentGradeHistory",
            &menu,
            false,
        ),
    ] {
        let mut machine = page(source)?;
        assert_eq!(
            machine.start()?,
            PageStep::Request(ScriptHttpRequest::Post {
                path: path.into(),
                form: form.iter().map(|&(k, v)| (k.into(), v.into())).collect(),
                multipart,
            })
        );
        assert_eq!(
            machine.resume(response("raw"))?,
            PageStep::Done(RawPayload::Single("raw".into()))
        );
    }
    Ok(())
}

#[test]
fn reordered_headers_orphan_rows_and_detached_attempts() -> Result<()> {
    let exam = "<table><tr><th>Venue</th><th>Exam Date</th><th>Course Code</th></tr>
        <tr><td>AB1</td><td>16-Nov-2023</td><td>CSE2001</td></tr></table>";
    check(
        &page(EXAMS)?,
        &spec::EXAM_SCHEDULE,
        &RawPayload::Single(exam.into()),
        exam_schedule::parse_schedule(exam, SEM, NOW),
    )?;
    // The reference parsers' cases with an anchor in the first column and details above the course.
    for (source, reference) in [
        (
            GRADES,
            include_str!("../../vtop-proto/src/parser/grades.rs"),
        ),
        (
            HISTORY,
            include_str!("../../vtop-proto/src/parser/grade_history.rs"),
        ),
    ] {
        let html = reference
            .split_once("let html = r#\"")
            .unwrap()
            .1
            .split_once("\"#;")
            .unwrap()
            .0;
        let raw = RawPayload::Single(html.into());
        if source == GRADES {
            let expected = grades::parse_grade_view(html, SEM, NOW);
            assert_eq!(expected.courses.len(), 2);
            check(&page(source)?, &spec::GRADES, &raw, expected)?;
        } else {
            let expected = grade_history::parse_grade_history(html, NOW);
            assert_eq!(expected.records[0].attempts.len(), 1);
            check(&page(source)?, &spec::GRADE_HISTORY, &raw, expected)?;
        }
    }
    Ok(())
}

#[test]
fn calendar_sorts_months_and_preserves_events_within_each_day() -> Result<()> {
    let preview = r#"<button onclick="processViewCalendar('01-NOV-2026')">Nov</button>
        <a onclick="processViewCalendar('invalid')">Skip</a>
        <a onclick='processViewCalendar("01-OCT-2026")'>Oct</a>"#;
    let november = "<td><span>1</span><span>Holiday - General</span></td>";
    let october = "<td><span>31</span><span>(Orphan)</span><span>CAT - II - Freshers</span>
        <span>(Exam (Lab))</span><span>Holiday - General</span><span><span>Extra</span></span></td>";
    let mut entries = calendar::parse_calendar_month(october, "01-OCT-2026");
    entries.extend(calendar::parse_calendar_month(november, "01-NOV-2026"));
    let raw = RawPayload::Multi(vec![preview.into(), november.into(), october.into()]);
    check(
        &page(CALENDAR)?,
        &spec::ACADEMIC_CALENDAR,
        &raw,
        AcademicCalendarData {
            entries,
            semester_id: SEM.into(),
            update_time: NOW,
        },
    )
}
