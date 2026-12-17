//! Run the same cached HTML through the Luau worker and the reference parsers.
//! For proxy coverage, replay actual requests against the Worker's fixture map.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use mlua::Result;
use serde_json::{Value, json};
use vmate_script::protocol::{
    Args, HttpResponse, PageStep, RawPayload, ScriptChangeTone, ScriptHttpRequest, VtopPageMachine,
    install_protocol_globals,
};
use vmate_script::{Capabilities, FixedClock, PackSource, TracingSink, Vm, VmProfile};
use vtop_proto::http::Request;
use vtop_proto::inputs::{CourseId, CourseType, SemesterId};
use vtop_proto::machine::Signed;
use vtop_proto::parser::{attendance, calendar, faculty, grades, marks, timetable};
use vtop_proto::{pages, spec};

const NOW: u64 = 1_700_000_000;
const SEM: &str = "AP2026271";
const COURSE: &str = "AP2026271000123";
const GRADE_SEM: &str = "AP2025261";
const GRADE_COURSE: &str = "AP2025261000123";
const MONTH: &str = "01-OCT-2026";
const DETAILS: [&str; 5] = [
    "semesters",
    "full_attendance",
    "grade_details",
    "faculty_detail",
    "calendar_month",
];

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../vtop-proto/tests/fixtures")
}

fn fixture(name: &str, trimmed: bool) -> String {
    let dir = if trimmed {
        fixtures().join("trimmed")
    } else {
        fixtures()
    };
    fs::read_to_string(dir.join(format!("{name}.html"))).unwrap()
}

fn pack() -> Result<PackSource> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts");
    let mut pack = PackSource::default();
    for dir in ["shared", "vtop"] {
        for entry in fs::read_dir(root.join(dir))? {
            let file = entry?.path();
            if file.extension().is_some_and(|ext| ext == "luau") {
                pack.insert(
                    file.strip_prefix(&root).unwrap().to_str().unwrap(),
                    fs::read(&file)?,
                )?;
            }
        }
    }
    Ok(pack)
}

fn module(name: &str) -> &str {
    match name {
        "full_attendance" => "attendance_detail",
        "exam_schedule" => "exams",
        "grade_view" => "grades",
        "mentor_details" | "mentor_messages" => "mentor",
        "calendar_months" => "calendar",
        _ => name,
    }
}

fn page(pack: &PackSource, name: &str) -> Result<(VtopPageMachine, Args)> {
    let vm = Vm::with_setup(
        VmProfile::Worker,
        FixedClock(NOW as i64 * 1000),
        Capabilities::default(),
        pack.clone(),
        TracingSink::default(),
        |lua| install_protocol_globals(lua, false),
    )?;
    let semester = match module(name) {
        "semesters" | "faculty_detail" | "biometric" | "mentor" | "profile" | "grade_history" => {
            None
        }
        "grade_details" => Some(GRADE_SEM),
        _ => Some(SEM),
    };
    let args: &[(&str, &str)] = match name {
        "full_attendance" => &[("course_id", COURSE), ("course_type", "ETH")],
        "grade_details" => &[("course_id", GRADE_COURSE)],
        "faculty_detail" => &[("emp_id", "70123")],
        "calendar_month" => &[("cal_date", MONTH)],
        "biometric" => &[("date", "01/07/2026")],
        _ => &[],
    };
    let args = args.iter().map(|&(k, v)| (k.into(), v.into())).collect();
    let source = format!("return import('vtop/{}')", module(name));
    let machine = VtopPageMachine::new(
        vm,
        &source,
        semester,
        &args,
        "token".into(),
        "student".into(),
    )?;
    Ok((machine, args))
}

fn reference(name: &str, html: &str) -> (Value, bool) {
    match name {
        "semesters" => {
            let data = timetable::parse_semid_timetable(html, NOW);
            (json!(data), (spec::SEMESTERS.is_empty)(&data))
        }
        "full_attendance" => {
            let data = attendance::parse_full_attendance(html, SEM, COURSE, "ETH", NOW);
            (json!(data), (spec::FULL_ATTENDANCE.is_empty)(&data))
        }
        "grade_details" => {
            let data = grades::parse_grade_view_details(html, GRADE_SEM, GRADE_COURSE, NOW);
            (json!(data), (spec::GRADE_DETAILS.is_empty)(&data))
        }
        "faculty_detail" => {
            let data = faculty::parse_faculty_detail(html, "70123", NOW);
            (json!(data), (spec::FACULTY_DETAIL.is_empty)(&data))
        }
        "calendar_month" => {
            let entries = calendar::parse_calendar_month(html, MONTH);
            (json!(entries), entries.is_empty())
        }
        _ => unreachable!(),
    }
}

#[test]
fn detail_parsers_match_rust_on_every_fixture() -> Result<()> {
    let pack = pack()?;
    for name in DETAILS {
        let (machine, args) = page(&pack, name)?;
        let check = |label: &str, html: String| -> Result<()> {
            let (expected, empty) = reference(name, &html);
            let actual = machine.parse_raw(&RawPayload::Single(html), &args)?;
            assert_eq!(actual, expected, "{name} on {label}");
            assert_eq!(machine.is_empty(&actual)?, empty, "{name} on {label}");
            Ok(())
        };
        check("empty", String::new())?;
        for html in [
            "<table><tr><th>Status</th><th>Date</th><th>Slot</th></tr><tr><td>Present</td><td>31/10/2026</td><td>A1</td></tr></table>",
            "<td><span>2</span><span>(orphan)</span><span>CAT - II - Freshers</span><span>(one (two))</span><span>Holiday</span></td>",
            "<select id='semesterSubId'><option value=' S '>Summer - AMR</option></select>",
            "<tr><td>Other role</td><td>Advisor</td></tr>",
            "<table><tr><th>Class Number: 1</th><th>Course Type: ETH</th></tr>
             <tr><th>Sl.No.</th><td>Extra</td><th>Mark Title</th><th>Max</th><th>Weightage</th>
             <th>Status</th><th>Scored</th><th>Weighted Mark</th></tr>
             <tr><td>1</td><td>-</td><td>Quiz</td><td>10</td><td>5</td>
             <td>Present</td><td>9</td><td>4.5</td></tr></table>",
        ] {
            check("edge case", html.into())?;
        }
        if name == "grade_details" {
            // Reuse the multi-class, shifted and reordered tables from the Rust unit tests.
            let source = include_str!("../../vtop-proto/src/parser/grades.rs");
            for raw in source.split("= r#\"").skip(1) {
                if let Some((html, _)) = raw.split_once("\"#;") {
                    check("inline grades fixture", html.into())?;
                }
            }
        }
        for entry in fs::read_dir(fixtures())? {
            let file = entry?.path();
            if file.extension().is_some_and(|ext| ext == "html") {
                let stem = file.file_stem().unwrap().to_str().unwrap();
                check(stem, fixture(stem, false))?;
                check(&format!("trimmed/{stem}"), fixture(stem, true))?;
            }
        }
        let mut snapshot: Value = serde_json::from_str(&fs::read_to_string(
            fixtures().join(format!("{name}.expected.json")),
        )?)
        .unwrap();
        if let Some(timestamp) = snapshot.get_mut("update_time") {
            *timestamp = NOW.into();
        }
        let data = machine.parse_raw(&RawPayload::Single(fixture(name, false)), &args)?;
        assert_eq!(data, snapshot, "{name}");
        assert!(!machine.is_empty(&data)?);
        assert!(machine.diff(&data, &data)?.is_empty());
    }
    Ok(())
}

fn response(url: String, body: String) -> HttpResponse {
    HttpResponse {
        status: 200,
        url,
        location: None,
        body,
    }
}

#[test]
fn detail_requests_match_the_page_contract() -> Result<()> {
    let pack = pack()?;
    let signed = Signed {
        base_url: "https://vtop.example".into(),
        csrf: "token".into(),
        registration_number: "student".into(),
    };
    let semester = SemesterId::parse(SEM).unwrap();
    let cases = [
        (
            spec::SEMESTERS.name,
            spec::SEMESTERS.args,
            true,
            pages::semesters(&signed),
        ),
        (
            spec::FULL_ATTENDANCE.name,
            spec::FULL_ATTENDANCE.args,
            false,
            pages::full_attendance(
                &signed,
                &semester,
                &CourseId::parse(COURSE).unwrap(),
                &CourseType::parse("ETH").unwrap(),
            ),
        ),
        (
            spec::GRADE_DETAILS.name,
            spec::GRADE_DETAILS.args,
            false,
            pages::grade_view_details(
                &signed,
                &SemesterId::parse(GRADE_SEM).unwrap(),
                &CourseId::parse(GRADE_COURSE).unwrap(),
            ),
        ),
        (
            spec::FACULTY_DETAIL.name,
            spec::FACULTY_DETAIL.args,
            true,
            pages::faculty_detail(&signed, "70123", NOW),
        ),
        (
            "calendar_month",
            &["cal_date"],
            false,
            pages::calendar_month(&signed, &semester, MONTH),
        ),
    ];
    for (name, keys, any_semester, expected) in cases {
        let (mut machine, args) = page(&pack, name)?;
        assert_eq!(machine.meta.name, name);
        assert_eq!(machine.meta.args, keys);
        assert_eq!(machine.meta.any_semester, any_semester);
        assert_eq!(machine.meta.version, 1);
        let PageStep::Request(ScriptHttpRequest::Post {
            path,
            form,
            multipart: false,
        }) = machine.start()?
        else {
            panic!("{name} needs a form POST")
        };
        let url = signed.url(&path);
        let pairs: Vec<_> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        // VTOP's menu writes its JavaScript nocache expression literally.
        let request = if name == "semesters" {
            Request::post(
                &url,
                pairs
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join("&"),
            )
        } else {
            Request::form(&url, &pairs)
        };
        assert_eq!(request, expected, "{name}");
        let html = fixture(name, false);
        let PageStep::Done(raw) = machine.resume(response(url, html.clone()))? else {
            panic!("{name} issued an extra request")
        };
        assert_eq!(machine.parse_raw(&raw, &args)?, reference(name, &html).0);
        assert_eq!(raw, RawPayload::Single(html));
    }
    Ok(())
}

#[test]
fn trimmed_pages_parse_like_the_originals() -> Result<()> {
    #[derive(serde::Deserialize)]
    struct Vector {
        paths: BTreeMap<String, String>,
    }
    let Vector { paths } =
        serde_json::from_str(include_str!("../../vmate-shared/vectors/proxy_trim.json")).unwrap();
    let pack = pack()?;
    let mut tested = BTreeSet::new();
    let mut covered = BTreeSet::new();
    for name in paths.values() {
        let script = module(name);
        if !tested.insert(script) {
            continue;
        }
        let replay = |trimmed| -> Result<(Vec<String>, Value)> {
            let (mut machine, args) = page(&pack, name)?;
            let mut requests = Vec::new();
            let mut step = machine.start()?;
            loop {
                match step {
                    PageStep::Done(raw) => {
                        let data = machine.parse_raw(&raw, &args)?;
                        assert!(
                            !machine.is_empty(&data)?,
                            "{script} silently parsed nothing"
                        );
                        return Ok((requests, data));
                    }
                    PageStep::Request(ScriptHttpRequest::Post { path, .. }) => {
                        let fixture_name = &paths[&path];
                        requests.push(path.clone());
                        assert!(requests.len() <= 32, "{script} did not finish");
                        step = machine.resume(response(path, fixture(fixture_name, trimmed)))?;
                    }
                    PageStep::Request(_) => panic!("unexpected GET for {script}"),
                }
            }
        };
        let original = replay(false)?;
        covered.extend(original.0.iter().cloned());
        assert_eq!(original, replay(true)?, "{script} changed after trimming");
    }
    for path in paths.keys() {
        assert!(covered.contains(path), "missing proxy replay for {path}");
    }
    assert!(tested.contains("marks") && tested.contains("attendance"));
    Ok(())
}

#[test]
fn awkward_summary_pages_match_rust_before_and_after_trimming() -> Result<()> {
    let pack = pack()?;
    for name in ["attendance", "marks"] {
        let (machine, args) = page(&pack, name)?;
        for stem in [name.to_owned(), format!("awkward_{name}")] {
            let html = fixture(&stem, false);
            let expected = match name {
                "attendance" => json!(attendance::parse_attendance(&html, SEM, NOW)),
                _ => json!(marks::parse_marks(&html, SEM, NOW)),
            };
            for body in [html, fixture(&stem, true)] {
                let actual = machine.parse_raw(&RawPayload::Single(body), &args)?;
                assert_eq!(actual, expected, "{stem}");
            }
        }
    }
    Ok(())
}

#[test]
fn attendance_corrections_cancel_duplicate_slots_before_pairing() -> Result<()> {
    let (machine, args) = page(&pack()?, "full_attendance")?;
    let statuses = |a: &str, b: &str| {
        let row = |s: &str| {
            format!(
                "<tr><td>1</td><td>1-Jul-2026</td><td>A1</td><td>Wed</td><td>{s}</td><td></td></tr>"
            )
        };
        machine.parse_raw(
            &RawPayload::Single(format!("<table>{}{}</table>", row(a), row(b))),
            &args,
        )
    };
    let before = statuses("Present", "On Duty")?;
    assert!(
        machine
            .diff(&before, &statuses("On Duty", "Present")?)?
            .is_empty()
    );
    let after = statuses("On Duty", "Absent")?;
    let changes = machine.diff(&before, &after)?;
    assert_eq!(changes.len(), 1);
    assert!(changes[0].urgent);
    let delta = changes[0].delta.as_ref().unwrap();
    assert_eq!(delta.before.as_deref(), Some("Present"));
    assert_eq!(delta.after, "Absent");
    assert_eq!(delta.tone, ScriptChangeTone::Danger);
    Ok(())
}

#[test]
fn month_uses_the_semester_calendar_change_rules() -> Result<()> {
    let (machine, args) = page(&pack()?, "calendar_month")?;
    let entries = |kind: &str| {
        machine.parse_raw(
            &RawPayload::Single(format!(
                "<td><span>1</span><span>{kind} - General</span></td>"
            )),
            &args,
        )
    };
    let before = entries("Instructional Day")?;
    let after = entries("Holiday")?;
    let changes = machine.diff(&before, &after)?;
    assert_eq!(changes.len(), 1);
    assert_eq!(
        changes[0].delta.as_ref().unwrap().tone,
        ScriptChangeTone::Positive
    );
    assert!(machine.diff(&after, &json!([]))?.is_empty());
    Ok(())
}
