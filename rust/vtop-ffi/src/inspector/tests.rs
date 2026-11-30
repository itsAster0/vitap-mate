use std::fs;
use std::path::PathBuf;

use super::history::{activity_bytes, activity_save, activity_trim};
use super::runs::{PageHit, RunTrigger, WAITING, runs_of, settle_otp};
use super::*;

fn parse(text: &str) -> Vec<LogLine> {
    text.lines()
        .filter_map(|line| LogLine::parse(line.trim()))
        .collect()
}

fn runs(text: &str, since: i64) -> Vec<Run> {
    runs_of(&group_flows(&parse(text)), since)
}

/// "Label (reason) State → ...".
fn chain(run: &Run) -> String {
    let steps: Vec<String> = run
        .steps
        .iter()
        .map(|step| {
            let reason = step
                .reason
                .as_ref()
                .map(|reason| format!(" ({reason})"))
                .unwrap_or_default();
            format!("{}{reason} {:?}", step.label, step.state)
        })
        .collect();
    steps.join(" → ")
}

fn temp_dir(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("vtop-ffi-inspector-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("logs")).unwrap();
    dir
}

// Real lines from the emulator's app.jsonl.
const SAMPLE: &str = r#"
    {"ev":"start","flow":"e6995947","l":"info","msg":"core_init start","src":"flow","step":"core_init","t":1793868775720}
    {"flow":"e6995947","l":"info","ms":0,"msg":"done","outcome":"ok","src":"core.new","t":1793868775727}
    {"ev":"done","flow":"e6995947","l":"info","ms":"10","msg":"core_init done","src":"flow","step":"core_init","t":1793868775728,"outcome":"ok"}
    {"l":"info","msg":"tab timetable","src":"ui.shell","t":1793868776070}
    {"ev":"start","flow":"aa","l":"info","msg":"attendance.refresh start","src":"flow","step":"attendance.refresh","t":1793868777000}
    {"flow":"aa","l":"warn","ms":812,"msg":"done","outcome":"Offline","error":"no route to host","src":"core.fetch_attendance","t":1793868777812,"regno":"23BCE1234"}
    {"ev":"failed","flow":"aa","l":"warn","ms":"815","msg":"attendance.refresh failed: Offline","src":"flow","step":"attendance.refresh","t":1793868777815,"outcome":"Offline"}
    {"ev":"start","flow":"bb","l":"info","msg":"timetable.refresh start","src":"flow","step":"timetable.refresh","t":1793868779000}
"#;

#[test]
fn parses_fields_and_keeps_the_rest() {
    let line = LogLine::parse(
        r#"{"flow":"aa","l":"warn","ms":812,"msg":"done \"q\" é\n","outcome":"Offline","src":"core.x","t":5,"regno":"23BCE1234","ok":true,"n":null,"nested":{"a":[1,"}"]}}"#,
    )
    .unwrap();
    assert_eq!(
        (line.t, line.level, line.src.as_str(), line.msg.as_str()),
        (5, LogLevel::Warn, "core.x", "done \"q\" é\n")
    );
    assert_eq!(
        (
            line.flow.as_deref(),
            line.regno.as_deref(),
            line.ms,
            line.outcome.as_deref()
        ),
        (Some("aa"), Some("23BCE1234"), Some(812), Some("Offline"))
    );
    let fields: HashMap<String, String> = [("ok", "true"), ("nested", r#"{"a":[1,"}"]}"#)]
        .map(|(k, v)| (k.into(), v.into()))
        .into();
    assert_eq!(line.fields, fields);
    assert!(LogLine::parse(r#"{"t":1,"msg":"torn"#).is_none());
}

#[test]
fn groups_flows_newest_first_and_filters() {
    let lines = parse(SAMPLE);
    let flows: Vec<FlowSummary> = group_flows(&lines).iter().map(Flow::summary).collect();
    let ids: Vec<&str> = flows.iter().map(|flow| flow.id.as_str()).collect();
    assert_eq!(ids, ["bb", "aa", "e6995947"]);
    let [running, failed, init] = &flows[..] else {
        panic!()
    };
    assert_eq!(
        (
            running.name.as_str(),
            running.ms,
            running.outcome.as_deref()
        ),
        ("timetable.refresh", None, None)
    );
    assert_eq!(
        (
            failed.name.as_str(),
            failed.ms,
            failed.outcome.as_deref(),
            failed.lines
        ),
        ("attendance.refresh", Some(815), Some("Offline"), 3)
    );
    assert_eq!(
        failed.last_warning.as_deref(),
        Some("flow: attendance.refresh failed: Offline")
    );
    assert_eq!(
        (
            init.name.as_str(),
            init.ms,
            init.outcome.as_deref(),
            init.start_t
        ),
        ("core_init", Some(10), Some("ok"), 1793868775720)
    );

    let dir = temp_dir("filters");
    fs::write(
        dir.join("logs/app.jsonl"),
        SAMPLE.lines().map(str::trim).collect::<Vec<_>>().join("\n") + "\n",
    )
    .unwrap();
    let view = LogView::open(&dir, 2000);
    assert!(view.poll());
    let ids = |flows: Vec<FlowSummary>| flows.into_iter().map(|flow| flow.id).collect::<Vec<_>>();
    assert_eq!(ids(view.flows(LogLevel::Warn, String::new())), ["aa"]);
    assert_eq!(ids(view.flows(LogLevel::Trace, "No Route".into())), ["aa"]);
    assert_eq!(view.flows(LogLevel::Trace, String::new()).len(), 3);
    assert_eq!(
        view.flow("aa".into(), LogLevel::Warn).unwrap().lines.len(),
        2
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn tail_reads_appends_rolls_and_keeps_the_last_n() {
    let dir = temp_dir("tail");
    let log = dir.join("logs/app.jsonl");
    let line = |n: i64| {
        format!(
            r#"{{"t":{n},"l":"info","src":"s","msg":"m{n}","flow":"f{}"}}"#,
            n % 3
        ) + "\n"
    };
    let times = |view: &LogView| view.lines().iter().map(|line| line.t).collect::<Vec<_>>();
    fs::write(
        log.with_extension("jsonl.1"),
        (1..=5).map(line).collect::<String>(),
    )
    .unwrap();
    fs::write(
        &log,
        (6..=8).map(line).collect::<String>() + r#"{"t":9,"l":"in"#,
    )
    .unwrap();
    let view = LogView::open(&dir, 6);
    assert!(view.poll());
    assert_eq!(times(&view), (3..=8).collect::<Vec<_>>());
    assert!(!view.poll());
    // The torn line completes, one more arrives.
    let mut text = fs::read_to_string(&log).unwrap();
    text += &(r#"fo","src":"s","msg":"m9"}"#.to_string() + "\n" + &line(10));
    fs::write(&log, text).unwrap();
    assert!(view.poll());
    assert_eq!(times(&view), (5..=10).collect::<Vec<_>>());
    // Roll-over: app.jsonl -> .1, a new app.jsonl.
    fs::rename(&log, log.with_extension("jsonl.1")).unwrap();
    fs::write(&log, line(11)).unwrap();
    assert!(view.poll());
    assert_eq!(times(&view), (6..=11).collect::<Vec<_>>());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn route_fallback_and_a_udp_hit() {
    let list = runs(
        r#"
        {"ev":"start","flow":"a1","msg":"semesters.refresh start","src":"flow","step":"semesters.refresh","t":1000}
        {"flow":"a1","l":"warn","msg":"route failed; skipped for 5 min","route":"Proxy","src":"rust.route","t":1010}
        {"flow":"a1","ms":543,"msg":"udp fetch","src":"core.fetch_semesters","t":1545}
        {"flow":"a1","msg":"route used","route":"Udp","src":"core.fetch_semesters","t":1545}
        {"flow":"a1","ms":544,"msg":"done","outcome":"ok","src":"core.fetch_semesters","t":1546}
        {"ev":"done","flow":"a1","msg":"semesters.refresh done","outcome":"ok","src":"flow","step":"semesters.refresh","t":1561}
        "#,
        0,
    );
    let [run] = &list[..] else { panic!("{list:?}") };
    assert_eq!(
        (run.route.as_deref(), run.fallback.as_deref()),
        (Some("UDP"), Some("Proxy failed → UDP"))
    );
    let step = &run.steps[0];
    // A UDP call's first line comes when the answer is back: the span's ms gives its start.
    assert_eq!((step.start_t, step.end_t), (1002, Some(1546)));
    assert_eq!(
        step.pages,
        [PageHit {
            name: "UDP".into(),
            status: "200".into(),
            ms: Some(543)
        }]
    );
}

#[test]
fn expired_session_signs_in_waits_for_the_otp_then_fetches() {
    let list = runs(
        r#"
        {"ev":"start","flow":"a","msg":"timetable.refresh start","src":"flow","step":"timetable.refresh","t":1000}
        {"flow":"a","msg":"refreshing","src":"ui.timetable","state":"refreshing","t":1001,"trigger":"open"}
        {"flow":"a","msg":"session expired, signing in again","src":"core.fetch_timetable","t":1100}
        {"flow":"a","msg":"auth.flow#1 start login requested","src":"rust.auth","t":1101}
        {"flow":"a","msg":"auth.flow#1 captcha captcha answer was rejected, retrying login","src":"rust.auth","t":1500}
        {"flow":"a","msg":"response vtop.vitap.ac.in/vtop/login 200 108ms","src":"rust.network","t":1600}
        {"flow":"a","msg":"auth.flow#1 otp security OTP verification is required","src":"rust.auth","t":2000}
        {"flow":"a","ms":1000,"msg":"done","outcome":"OtpRequired","src":"core.fetch_timetable","t":2001}
        {"ev":"failed","flow":"a","msg":"timetable.refresh failed: OtpRequired","outcome":"OtpRequired","src":"flow","step":"timetable.refresh","t":2002}
        {"ev":"start","flow":"b","msg":"fetch_otp.submit_otp start","src":"flow","step":"fetch_otp.submit_otp","t":9000}
        {"flow":"b","ms":500,"msg":"done","outcome":"ok","src":"core.submit_otp","t":9500}
        {"ev":"done","flow":"b","msg":"fetch_otp.submit_otp done","outcome":"ok","src":"flow","step":"fetch_otp.submit_otp","t":9501}
        {"ev":"start","flow":"c","msg":"timetable.refresh start","src":"flow","step":"timetable.refresh","t":9600}
        {"flow":"c","msg":"refreshing","src":"ui.timetable","state":"refreshing","t":9601,"trigger":"otp"}
        {"flow":"c","msg":"response vtop.vitap.ac.in/vtop/processViewTimeTable 200 90ms","src":"rust.network","t":9700}
        {"flow":"c","ms":100,"msg":"done","outcome":"ok","src":"core.fetch_timetable","t":9701}
        {"ev":"done","flow":"c","msg":"timetable.refresh done","outcome":"ok","src":"flow","step":"timetable.refresh","t":9702}
        "#,
        0,
    );
    let [run] = &list[..] else { panic!("{list:?}") };
    assert_eq!(run.flows, ["a", "c"]);
    assert_eq!(run.trigger, RunTrigger::Opened);
    assert_eq!(
        chain(run),
        "Timetable (Not signed in) Skipped → Sign in (2 tries) Done → OTP Done → Timetable Done"
    );
}

#[test]
fn an_otp_step_waits_until_cancelled_or_the_prompt_is_gone() {
    let text = r#"
        {"ev":"start","flow":"a","msg":"marks.refresh start","src":"flow","step":"marks.refresh","t":1000}
        {"flow":"a","ms":1,"msg":"done","outcome":"OtpRequired","src":"core.fetch_marks","t":1001}
        {"ev":"failed","flow":"a","msg":"marks.refresh failed","outcome":"OtpRequired","src":"flow","step":"marks.refresh","t":1002}
    "#;
    let mut list = runs(text, 0);
    assert!(list[0].waiting);
    assert_eq!(
        chain(&list[0]),
        "Marks (Not signed in) Skipped → OTP WaitingOtp"
    );
    settle_otp(&mut list, true, 0);
    assert!(list[0].waiting);
    settle_otp(&mut list, false, 0);
    assert_eq!(
        chain(&list[0]),
        "Marks (Not signed in) Skipped → OTP (Not entered) Skipped"
    );
    assert!(!list[0].waiting);
    let cancelled = runs(
        &(text.to_string()
            + r#"
        {"ev":"start","flow":"b","msg":"otp.cancel start","src":"flow","step":"otp.cancel","t":3000}
        {"ev":"done","flow":"b","msg":"otp.cancel done","outcome":"ok","src":"flow","step":"otp.cancel","t":3001}
        "#),
        0,
    );
    assert_eq!(
        chain(&cancelled[0]),
        "Marks (Not signed in) Skipped → OTP (Cancelled) Skipped"
    );
}

#[test]
fn sweep_failures_local_calls_and_cut_off_flows() {
    let list = runs(
        r#"
        {"ev":"start","flow":"s","msg":"sync.stale start","src":"flow","step":"sync.stale","t":1000}
        {"flow":"s","ms":0,"msg":"done","outcome":"ok","src":"core.cached_attendance","t":1001}
        {"flow":"s","msg":"response vtop.vitap.ac.in/vtop/processViewStudentAttendance 200 100ms","src":"rust.network","t":1100}
        {"flow":"s","ms":100,"msg":"done","outcome":"ok","src":"core.fetch_attendance","t":1101}
        {"flow":"s","ms":0,"msg":"done","outcome":"ok","src":"core.cached_marks","t":1102}
        {"flow":"s","msg":"request get_marks.send POST https://vtop.vitap.ac.in/vtop/x","src":"rust.network","t":1103}
        {"flow":"s","ms":30,"msg":"done","outcome":"Offline","src":"core.fetch_marks","t":1133}
        {"ev":"failed","flow":"s","msg":"sync.stale failed","outcome":"Stop","src":"flow","step":"sync.stale","t":1134}
        {"ev":"start","flow":"u","msg":"attendance.filter start","src":"flow","step":"attendance.filter","t":1200}
        {"ev":"done","flow":"u","msg":"attendance.filter done","outcome":"ok","src":"flow","step":"attendance.filter","t":1201}
        {"ev":"start","flow":"k","msg":"exams.refresh start","src":"flow","step":"exams.refresh","t":1300}
        {"flow":"k","msg":"fetching","src":"ui.exams","state":"fetching","t":1301,"trigger":"stale"}
        {"flow":"k","msg":"request get_exams.send POST https://vtop.vitap.ac.in/vtop/y","src":"rust.network","t":1302}
        "#,
        5000,
    );
    let [cut, sweep] = &list[..] else {
        panic!("{list:?}")
    };
    assert_eq!(chain(cut), "Exams (Interrupted) Skipped");
    assert!(!cut.running);
    assert_eq!(
        (sweep.title.as_str(), sweep.trigger),
        ("Background refresh", RunTrigger::Automatic)
    );
    assert_eq!(chain(sweep), "Attendance Done → Marks (No internet) Failed");
    assert!(sweep.failed);
}

#[test]
fn background_sync_skipped_or_notified() {
    let list = runs(
        r#"
        {"ev":"start","flow":"s1","msg":"sync.background start","src":"flow","step":"sync.background","t":1000}
        {"flow":"s1","msg":"skipped: OTP auto-fill isn't set up","src":"sync","t":1001}
        {"ev":"done","flow":"s1","ms":"2","msg":"sync.background done","outcome":"ok","src":"flow","step":"sync.background","t":1002}
        {"ev":"start","flow":"s2","msg":"sync.background start","src":"flow","step":"sync.background","t":2000}
        {"ev":"start","flow":"p2","msg":"sync.background.pages start","src":"flow","step":"sync.background.pages","t":2001}
        {"flow":"p2","msg":"response vtop.vitap.ac.in/vtop/processViewStudentAttendance 200 90ms","src":"rust.network","t":2100}
        {"flow":"p2","ms":100,"msg":"done","outcome":"ok","src":"core.fetch_attendance","t":2105}
        {"ev":"done","flow":"p2","ms":"110","msg":"sync.background.pages done","outcome":"ok","src":"flow","step":"sync.background.pages","t":2110}
        {"flow":"s2","msg":"background done","notified":"2","src":"sync","t":2200}
        {"ev":"done","flow":"s2","ms":"201","msg":"sync.background done","outcome":"ok","src":"flow","step":"sync.background","t":2201}
        "#,
        0,
    );
    let chains: Vec<String> = list.iter().map(chain).collect();
    assert_eq!(
        chains,
        [
            "Attendance Done → 2 changes notified Done",
            "Background sync (OTP auto-fill isn't set up) Skipped"
        ]
    );
}

#[test]
fn a_queued_page_waits_until_its_lane_starts() {
    let waiting = r#"
        {"ev":"start","flow":"q","msg":"marks.refresh start","src":"flow","step":"marks.refresh","t":1000}
        {"flow":"q","msg":"refreshing","src":"ui.marks","state":"refreshing","t":1001,"trigger":"open"}
        {"flow":"q","msg":"queued","page":"marks","src":"fetch.queue","t":1002}
    "#;
    let run = &runs(waiting, 0)[0];
    assert!(run.running);
    assert_eq!(chain(run), format!("Marks ({WAITING}) Running"));
    let started = waiting.to_string()
        + r#"{"flow":"q","msg":"started","page":"marks","src":"fetch.queue","t":3000}"#;
    assert_eq!(chain(&runs(&started, 0)[0]), "Marks Running");
}

#[test]
fn history_keeps_finished_runs_once_and_trims_the_oldest() {
    let dir = temp_dir("history");
    let flow = |id: &str, t: i64| {
        format!(
            r#"{{"ev":"start","flow":"{id}","msg":"marks.refresh start","src":"flow","step":"marks.refresh","t":{t}}}
{{"flow":"{id}","msg":"response vtop.vitap.ac.in/vtop/doStudentMarkView 200 90ms","src":"rust.network","t":{}}}
{{"flow":"{id}","ms":100,"msg":"done","outcome":"ok","src":"core.fetch_marks","t":{}}}
{{"ev":"done","flow":"{id}","msg":"marks.refresh done","outcome":"ok","src":"flow","step":"marks.refresh","t":{}}}
"#,
            t + 100,
            t + 105,
            t + 110
        )
    };
    let cache = dir.to_string_lossy().into_owned();
    fs::write(
        dir.join("logs/app.jsonl"),
        flow("a", 1000) + &flow("b", 2000),
    )
    .unwrap();
    activity_save(cache.clone(), 0);
    activity_save(cache.clone(), 0);
    let saved = history::load(&dir);
    let ids: Vec<&str> = saved.iter().map(|run| run.id.as_str()).collect();
    assert_eq!(ids, ["b", "a"]);
    assert_eq!(saved[0], runs(&flow("b", 2000), 0)[0]);
    // Older saved runs show after the logs' own; one the logs still hold shows once.
    fs::write(
        dir.join("logs/app.jsonl"),
        flow("b", 2000) + &flow("c", 3000),
    )
    .unwrap();
    let view = LogView::open(&dir, 2000);
    view.poll();
    let shown: Vec<String> = view
        .runs(0, false, true)
        .into_iter()
        .map(|run| run.id)
        .collect();
    assert_eq!(shown, ["c", "b", "a"]);
    // Kotlin's lines read back, and trimming drops whole lines from the front.
    let kotlin = r#"{"id":"k","flows":["k"],"title":"Marks","trigger":"AfterOtp","t":5,"steps":[{"label":"OTP","state":"WaitingOtp","t":5,"pages":[{"name":"Marks","status":"200"}],"count":1}]}"#;
    assert_eq!(
        history::decode(kotlin).map(|run| (run.trigger, run.waiting)),
        Some((RunTrigger::AfterOtp, true))
    );
    activity_trim(cache.clone(), activity_bytes(cache.clone()) - 1);
    let ids: Vec<String> = history::load(&dir).into_iter().map(|run| run.id).collect();
    assert_eq!(ids, ["b"]);
    let _ = fs::remove_dir_all(&dir);
}
