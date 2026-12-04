use std::fs;
use std::path::PathBuf;

use super::history::{activity_bytes, activity_save, activity_trim};
use super::*;
use vmate_domain::policy::inspector_runs::{RunTrigger, runs_of};

fn parse(text: &str) -> Vec<LogLine> {
    text.lines()
        .filter_map(|line| LogLine::parse(line.trim()))
        .collect()
}

fn runs(text: &str, since: i64) -> Vec<Run> {
    runs_of(&group_flows(&parse(text)), since)
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "vmate-core-inspector-{name}-{}",
        std::process::id()
    ));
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
