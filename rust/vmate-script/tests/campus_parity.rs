use std::fs;
use std::path::Path;

use mlua::Result;
use serde::Serialize;
use serde_json::{Value, json};
use vmate_script::protocol::*;
use vmate_script::{Capabilities, FixedClock, PackSource, ScriptLogSink, Vm, VmProfile};
use vtop_proto::http::{Request, Response};
use vtop_proto::machine::{Signed, Step};
use vtop_proto::spec::{self, PageSpec, Query};

const SEM: &str = "AP2026272";
const NOW: u64 = 1_700_000_000;
const BASE: &str = "https://vtop.example";

struct NoLogs;
impl ScriptLogSink for NoLogs {
    fn log(&self, _: tracing::Level, _: &str, _: &Value) {
        panic!("unexpected script log")
    }
}

fn vm(module: &str) -> Result<Vm> {
    let mut pack = PackSource::default();
    let path = format!("{module}.luau");
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts");
    pack.insert(&path, fs::read(scripts.join(&path))?)?;
    Vm::with_setup(
        VmProfile::Worker,
        FixedClock(NOW as i64 * 1000),
        Capabilities::default(),
        pack,
        NoLogs,
        |lua| install_protocol_globals(lua, false),
    )
}

fn page(module: &str, name: &str, semester: Option<&str>, args: &Args) -> Result<VtopPageMachine> {
    let member = if module == name || name == "faculty_directory" {
        String::new()
    } else {
        format!(".{name}")
    };
    let module = format!("vtop/{module}");
    VtopPageMachine::new(
        vm(&module)?,
        &format!("return import('{module}'){member}"),
        semester,
        args,
        "token".into(),
        "student".into(),
    )
}

// Drive the Rust spec and Luau coroutine in lockstep. The menu builder sends the
// nocache expression literally, so compare its decoded pairs before URL encoding.
fn check<T: Serialize>(
    module: &str,
    spec: &PageSpec<T>,
    query: Query<'_>,
    bodies: &[&str],
) -> Result<()> {
    let args: Args = query
        .args
        .iter()
        .map(|&(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
    let mut script = page(module, spec.name, query.semester, &args)?;
    assert_eq!(script.meta.name, spec.name);
    assert_eq!(script.meta.args, spec.args);
    assert_eq!(script.meta.any_semester, query.semester.is_none());
    let signed = Signed {
        base_url: BASE.into(),
        csrf: "token".into(),
        registration_number: "student".into(),
    };
    let mut reference = (spec.build)(&query).unwrap()(signed, NOW);
    let mut rust = reference.start();
    let mut luau = script.start()?;
    for &body in bodies {
        let Step::Send(expected) = rust else {
            panic!("missing request for {}", spec.name)
        };
        let PageStep::Request(ScriptHttpRequest::Post {
            path,
            form,
            multipart: false,
        }) = luau
        else {
            panic!("expected a form POST for {}", spec.name)
        };
        let url = format!("{BASE}{path}");
        let pairs: Vec<_> = form.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let request = if pairs.first().is_some_and(|p| p.0 == "verifyMenu") {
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
        assert_eq!(request, expected, "{}", spec.name);
        rust = reference.feed(Response {
            status: 200,
            headers: vec![],
            url: url.clone(),
            body: body.as_bytes().to_vec(),
        });
        luau = script.resume(HttpResponse {
            status: 200,
            url,
            location: None,
            body: body.into(),
        })?;
    }
    let Step::Done(Ok(expected)) = rust else {
        panic!("reference failed for {}", spec.name)
    };
    let PageStep::Done(raw) = luau else {
        panic!("extra request for {}", spec.name)
    };
    assert_eq!(
        raw,
        match bodies {
            [one] => RawPayload::Single((*one).into()),
            _ => RawPayload::Multi(bodies.iter().map(|s| s.to_string()).collect()),
        }
    );
    let actual = script.parse_raw(&raw, &args)?;
    assert_eq!(
        actual,
        serde_json::to_value(&expected).unwrap(),
        "{}",
        spec.name
    );
    assert_eq!(
        script.is_empty(&actual)?,
        (spec.is_empty)(&expected),
        "{}",
        spec.name
    );
    assert!(script.diff(&actual, &actual)?.is_empty());
    Ok(())
}

// Exercise the reference parsers' own HTML examples without copying their markup.
fn inline<'a>(source: &'a str, hash: &str) -> Vec<&'a str> {
    let end = format!("\"{hash}");
    source
        .split(&format!("= r{hash}\""))
        .skip(1)
        .filter_map(|tail| tail.split_once(&end).map(|(raw, _)| raw))
        .chain([""])
        .collect()
}

#[test]
fn campus_fixtures_and_proxy_copies() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../vtop-proto/tests/fixtures");
    let bio = Query {
        semester: None,
        args: &[("date", "18/07/2026")],
    };
    let emp = Query {
        semester: None,
        args: &[("emp_id", "70123")],
    };
    for dir in [root.clone(), root.join("trimmed")] {
        let fixture = |name: &str| fs::read_to_string(dir.join(format!("{name}.html"))).unwrap();
        check(
            "profile",
            &spec::PROFILE,
            Query::NONE,
            &[&fixture("profile")],
        )?;
        check("biometric", &spec::BIOMETRIC, bio, &[&fixture("biometric")])?;
        for name in ["mentor_messages", "awkward_messages"] {
            check(
                "mentor",
                &spec::MENTOR,
                Query::NONE,
                &[&fixture("mentor_details"), &fixture(name)],
            )?;
        }
        let list = fixture("faculty_directory");
        check(
            "faculty",
            &spec::FACULTY_DIRECTORY,
            Query::NONE,
            &["", &list],
        )?;
        check(
            "faculty",
            &spec::FACULTY_DIRECTORY,
            Query::NONE,
            &[&list, ""],
        )?;
        check(
            "faculty_detail",
            &spec::FACULTY_DETAIL,
            emp,
            &[&fixture("faculty_detail")],
        )?;
    }
    for raw in inline(include_str!("../../vtop-proto/src/parser/profile.rs"), "#") {
        check("profile", &spec::PROFILE, Query::NONE, &[raw])?;
    }
    for raw in inline(
        include_str!("../../vtop-proto/src/parser/biometric.rs"),
        "#",
    ) {
        check("biometric", &spec::BIOMETRIC, bio, &[raw])?;
    }
    for raw in inline(include_str!("../../vtop-proto/src/parser/faculty.rs"), "#") {
        check("faculty", &spec::FACULTY_DIRECTORY, Query::NONE, &["", raw])?;
        check("faculty_detail", &spec::FACULTY_DETAIL, emp, &[raw])?;
    }
    check("mentor", &spec::MENTOR, Query::NONE, &["", ""])?;
    Ok(())
}

#[test]
fn invalid_arguments_stop_before_request() -> Result<()> {
    for (module, name, key, bad) in [
        ("biometric", "biometric", "date", "31/02/2026"),
        ("coursepage", "course_page_classes", "course_id", "bad/id"),
        ("coursepage", "course_page_detail", "class_id", "../x"),
    ] {
        let mut args = Args::from([(key.into(), bad.into())]);
        args.insert("erp_id".into(), "70435".into());
        assert!(page(module, name, Some(SEM), &args)?.start().is_err());
    }
    Ok(())
}

#[test]
fn course_pages_and_materials() -> Result<()> {
    let classes = Query {
        semester: Some(SEM),
        args: &[("course_id", "AP2026272000055")],
    };
    let plan = Query {
        semester: Some(SEM),
        args: &[("erp_id", "70435"), ("class_id", "AP2026272000046")],
    };
    let examples = inline(
        include_str!("../../vtop-proto/src/parser/course_page.rs"),
        "##",
    );
    assert!(examples.len() >= 5);
    for raw in examples.into_iter().chain([
        r#"<table><tr><th>Class Nbr</th><th>Faculty</th><th>Action</th></tr>
        <tr><td>12</td><td>2 - Test - SAS</td><td><a href="javascript:processViewStudentCourseDetail('S','2','12')">View</a></td></tr></table>"#,
        "<table><tr><th>S.No.</th><th>Lecture Date</th><th>Lecture Topic:</th></tr><tr><td>1</td><td>17-07-2026</td><td>Intro</td></tr></table>"
    ]) {
        check("coursepage",&spec::COURSE_PAGE_COURSES,Query::for_semester(SEM),&[raw])?;
        check("coursepage",&spec::COURSE_PAGE_CLASSES,classes,&[raw])?;
        check("coursepage",&spec::COURSE_PAGE_DETAIL,plan,&[raw])?;
    }
    let machine = page("coursepage", "course_page_detail", Some(SEM), &Args::new())?;
    let changes = machine.diff(
        &json!({"lectures":[]}),
        &json!({
            "class":{"course_code":"ABC","course_title":"Science","course_type":"ELA"},
            "lectures":[{"topic":"Optics","materials":[{"path":"abc"},{"path":"abc"}]}]
        }),
    )?;
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].body, "New file · Optics");
    assert_eq!(changes[0].course_key.as_deref(), Some("ABC.lab"));
    Ok(())
}

#[test]
fn outings_forms_requests_and_notices() -> Result<()> {
    let source = include_str!("../../vtop-proto/src/parser/hostel.rs");
    let examples = inline(source, "##");
    assert!(examples.len() >= 6);
    for raw in examples.into_iter().chain(inline(source,"#")).chain([
        r#"<input id="purposeOfVisit" maxlength="25"><select id="outTimeHr"><option value="06">06</option><option value="22">22</option></select>
        <table id="BookingRequests"><tr><th>S.No</th><th>From Date</th><th>From Time</th><th>To Date</th><th>To Time</th><th>Status</th><th>Action</th></tr>
        <tr><td>1</td><td>2026-03-18 00:00:00.0</td><td>01:00 PM</td><td>22-Mar-2026</td><td>null</td>
        <td><span style="color:red">Waiting</span></td><td><button data-bookingId="L12" onclick="deleteStudentBookingInfo(this.getAttribute('data-bookingId'))">Cancel</button></td></tr></table>"#,
        r#"<span><span style="COLOR: red">Not eligible</span></span><table id="BookingRequests">
        <tr><th>Sl.No</th><th>Action</th><th>Pass</th></tr><tr><td>2</td>
        <td><a onclick="deleteStudentBookingInfo('L1')">Cancel</a></td><td><a data-url="/pass/P9?x=3">PDF</a></td></tr></table>"#,
    ]) {
        check("outings",&spec::GENERAL_OUTING,Query::NONE,&[raw])?;
        check("outings",&spec::VACATION_OUTING,Query::NONE,&[raw])?;
        check("outings",&spec::WEEKEND_OUTING,Query::NONE,&[raw])?;
    }
    let machine = page("outings", "weekend_outing", None, &Args::new())?;
    let row = |serial: &str, status: &str, place: &str| json!({"serial":serial,"date":"2026-03-29","place":place,"purpose":"Movie","time_slot":"AM","status":status,"pass_id":"","cancel_id":""});
    let changes = machine.diff(
        &json!({"records":[row("1","Pending","Town")]}),
        &json!({"records":[row("1","Approved","Home"),row("2","Declined","Town")]}),
    )?;
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].body, "Declined · Town, Sun 29 Mar");
    assert!(changes[0].urgent);
    assert_eq!(
        changes[0].delta.as_ref().unwrap().tone,
        ScriptChangeTone::Danger
    );
    Ok(())
}

fn backup(name: &str, args: &Args, calls: Vec<(&str, Option<Value>, Value)>) -> Result<Value> {
    let source = format!(
        "local spec = import('vitian/backup').{name} assert(spec.page == '{name}') return spec"
    );
    let mut machine = VitianMachine::new(vm("vitian/backup")?, &source, Some(SEM), args)?;
    let mut step = machine.start()?;
    for (endpoint, body, response) in calls {
        assert_eq!(
            step,
            VitianStep::Call {
                endpoint: endpoint.into(),
                body
            }
        );
        step = machine.resume(response)?;
    }
    let VitianStep::Done(value) = step else {
        panic!("unexpected call {step:?}")
    };
    Ok(value)
}

fn wire<T: serde::de::DeserializeOwned + Serialize>(actual: Value, expected: Value) {
    assert_eq!(actual, expected);
    let typed: T = serde_json::from_value(actual).unwrap();
    assert_eq!(serde_json::to_value(typed).unwrap(), expected);
}

fn registered() -> Value {
    json!({"coursePage":[
        {"semesterSubId":"AP0","classId":"C","empName":"Other"},
        {"semesterSubId":SEM,"classId":"C","courseCode":"CS","courseTitle":"Systems","courseType":"ELA","roomNumber":"AB-2 - 114","empName":"Dr.  Rao"}
    ]})
}

fn summary() -> Value {
    json!({"viewAttendanceCal":[
        {"semesterSubId":"AP0","courseId":"ID","courseType":"ELA","classId":"other"},
        {"semesterSubId":SEM,"courseId":"ID","courseType":"ELA","classId":"C","classGroupId":"G",
        "slotName":"L7+L8","patternId":3,"attendanceSlot":"L7","courseCode":"CS","courseTitle":"Systems",
        "totalStudentUnits":"20.0","totalUnits":25,"attendancePercentage":"80.0"}
    ]})
}

#[test]
fn vitian_attendance_and_calculator() -> Result<()> {
    wire::<vtop_proto::types::AttendanceData>(
        backup(
            "attendance",
            &Args::new(),
            vec![
                ("attendanceView", None, summary()),
                ("studentRegisteredCourse", None, registered()),
            ],
        )?,
        json!({"semester_id":SEM,"update_time":NOW,"records":[{
            "serial":"1","category":"","course_name":"CS - Systems - Embedded Lab","course_code":"C - L7+L8 - 114",
            "course_type":"ELA","faculty_detail":"Dr. Rao","classes_attended":"20","total_classes":"25",
            "attendance_percentage":"80%","attendence_fat_cat":"-","debar_status":"-","course_id":"ID"
        }]}),
    );
    let args = Args::from([
        ("course_id".into(), "ID".into()),
        ("course_type".into(), "ELA".into()),
    ]);
    wire::<vtop_proto::types::FullAttendanceData>(
        backup(
            "full_attendance",
            &args,
            vec![
                ("attendanceView", None, summary()),
                (
                    "acadAttendanceCalculator",
                    Some(
                        json!({"semesterSubId":SEM,"classId":"C","classGrpId":"G","courseId":"ID","courseType":"ELA","patternId":3,"attendanceSlot":"L7"}),
                    ),
                    json!({"attendanceDetail":[{"attendanceDate":"13-11-2026","attendanceDay":"Friday","attendanceSlot":"L7","classTime":"04:00 PM - 04:50 PM","attendanceStatus":"O"}]}),
                ),
            ],
        )?,
        json!({"semester_id":SEM,"course_id":"ID","course_type":"ELA","update_time":NOW,"records":[{
            "serial":"1","date":"13-11-2026","day_time":"FRI / 16:00-16:50","slot":"L7","status":"On Duty","remark":""
        }]}),
    );
    assert_eq!(
        backup(
            "full_attendance",
            &Args::new(),
            vec![("attendanceView", None, summary())]
        )?,
        Value::Null
    );
    Ok(())
}

#[test]
fn vitian_timetable_splits_labs_and_refuses_incomplete_data() -> Result<()> {
    let run = |end: &str| {
        backup(
            "timetable",
            &Args::new(),
            vec![
                (
                    "allDayTimetable",
                    None,
                    json!({"timeTable":{"SUN":[{"semesterSubId":"OTHER"}],"Monday":[
            {"semesterSubId":SEM,"classId":"C","courseCode":null,"courseTitle":"Systems","courseType":"ELA",
            "classStartTime":"02:00 PM","classEndTime":end,"slotName":"L7+L8"}]}}),
                ),
                ("studentRegisteredCourse", None, registered()),
            ],
        )
    };
    let slot = |serial: &str, label: &str, start: &str, end: &str| {
        json!({"serial":serial,"day":"MON","slot":label,
        "course_code":"CS","name":"Systems","course_type":"ELA","start_time":start,"end_time":end,
        "block":"AB-2","room_no":"114","kind":"Lab","credits":"","faculty":"Dr. Rao"})
    };
    wire::<vtop_proto::types::TimetableData>(
        run("15:40")?,
        json!({"semester_id":SEM,"update_time":NOW,
        "courses":[{"course_code":"CS","course_type":"Embedded Lab","name":"Systems","credits":""}],
        "slots":[slot("1","L7","14:00","14:50"),slot("2","L8","14:50","15:40")]}),
    );
    assert_eq!(run("invalid")?, Value::Null);
    Ok(())
}

#[test]
fn vitian_marks_and_exams() -> Result<()> {
    let mark = |name: &str, score: i32, status: &str| {
        json!({"markTitle":name,"marksGiven":score,"maxMark":"20.0",
        "weightagePercent":10,"weightageMarkView":score/2,"studentStatus":status,"remark":format!("{score}.0")})
    };
    let response = json!({"status":"ok","other":[{"semesterSubId":"AP0"}],"Fall":[{
        "semesterSubId":SEM,"courseCode":"CS","courseTitle":"Systems","courseType":"ELA","slotName":"L7+L8",
        "studentMarkList":[mark("Quiz 10",0,"A"),mark("Quiz 2",18,"P")]
    }]});
    wire::<vtop_proto::types::MarksData>(
        backup(
            "marks",
            &Args::new(),
            vec![
                ("activeSemMarkView", None, response),
                ("studentRegisteredCourse", None, registered()),
            ],
        )?,
        json!({"semester_id":SEM,"update_time":NOW,"records":[{
            "serial":"1","coursecode":"CS","coursetitle":"Systems","coursetype":"Embedded Lab","slot":"L7+L8","faculity":"Dr. Rao","marks":[
                {"serial":"1","markstitle":"Quiz 2","maxmarks":"20","weightage":"10","status":"Present","scoredmark":"18.0","weightagemark":"9","remark":""},
                {"serial":"2","markstitle":"Quiz 10","maxmarks":"20","weightage":"10","status":"Absent","scoredmark":"0.0","weightagemark":"0","remark":""}
            ]
        }]}),
    );
    let paper = |seat: &str| {
        json!({"classId":format!("{SEM}123"),"courseCode":"CS","courseTitle":"Systems","courseType":"ELA",
        "slot":"L7","examDate":"20-11-2026","examSession":"FN","examTime":"10:00 AM","venue":null,"seatNo":seat})
    };
    let exam = |serial: &str, seat: &str, location: &str| {
        json!({"serial":serial,"slot":"L7","course_id":format!("{SEM}123"),
        "course_code":"CS","course_name":"Systems","course_type":"ELA","exam_date":"20-11-2026","exam_session":"FN",
        "exam_time":"10:00 AM","venue":"-","seat_no":seat,"seat_location":location,"reporting_time":"09:30 AM"})
    };
    wire::<vtop_proto::types::ExamScheduleData>(
        backup(
            "exam_schedule",
            &Args::new(),
            vec![(
                "examScheduleView",
                None,
                json!({"CAT1":[{"classId":"AP0"}]," FAT ":[paper("30/R1C6/09:30 AM"),paper("09:30 AM")]}),
            )],
        )?,
        json!({"semester_id":SEM,"update_time":NOW,"exams":[{"exam_type":"FAT","records":[exam("1","30","R1C6"),exam("2","-","-")]}]}),
    );
    assert_eq!(
        backup(
            "marks",
            &Args::new(),
            vec![(
                "activeSemMarkView",
                None,
                json!({"Fall":[{"semesterSubId":"AP0"}]})
            )]
        )?,
        Value::Null
    );
    Ok(())
}

#[test]
fn vitian_semesters_and_mentor() -> Result<()> {
    wire::<vtop_proto::types::SemesterData>(
        backup(
            "semesters",
            &Args::new(),
            vec![(
                "getSemesterList",
                None,
                json!({"semesterList":[{"semesterSubId":null},{"semesterSubId":SEM,"semesterDescription":"Fall- AMR"}]}),
            )],
        )?,
        json!({"semesters":[{"id":SEM,"name":"Fall"}],"update_time":NOW}),
    );
    wire::<vtop_proto::types::MentorData>(
        backup(
            "mentor",
            &Args::new(),
            vec![
                (
                    "proctorDetail",
                    None,
                    json!({"employeeId":70123,"firstName":"Dr. Rao","cabin":null,"school":"SCOPE"}),
                ),
                (
                    "proctorMessage",
                    None,
                    json!({"proctorMessage":[{"message":"Meet  today","postedDate":"12 Nov"},{"message":""}]}),
                ),
            ],
        )?,
        json!({"update_time":NOW,"details":[{"label":"Faculty ID","value":"70123"},{"label":"Faculty Name","value":"Dr. Rao"},
        {"label":"School","value":"SCOPE"}],"messages":[{"fields":[{"label":"Message","value":"Meet today"},{"label":"Posted on","value":"12 Nov"}]}]}),
    );
    Ok(())
}
