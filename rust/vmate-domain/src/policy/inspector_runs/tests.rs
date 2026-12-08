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
fn route_fallback_from_proxy_to_direct() {
    let list = runs(
        r#"
        {"ev":"start","flow":"a1","msg":"semesters.refresh start","src":"flow","step":"semesters.refresh","t":1000}
        {"flow":"a1","l":"warn","msg":"route failed; skipped for 5 min","route":"Proxy","src":"rust.route","t":1010}
        {"flow":"a1","msg":"response vtop.vitap.ac.in/vtop/processViewTimeTable 200 120ms","src":"rust.network","t":1540}
        {"flow":"a1","msg":"route used","route":"Direct","src":"core.fetch_semesters","t":1545}
        {"flow":"a1","ms":544,"msg":"done","outcome":"ok","src":"core.fetch_semesters","t":1546}
        {"ev":"done","flow":"a1","msg":"semesters.refresh done","outcome":"ok","src":"flow","step":"semesters.refresh","t":1561}
        "#,
        0,
    );
    let [run] = &list[..] else { panic!("{list:?}") };
    assert_eq!(
        (
            run.route.as_deref(),
            run.route_kind,
            run.fallback.as_deref()
        ),
        (
            Some("Direct"),
            Some(Route::Direct),
            Some("Data saver failed — switched to Direct")
        )
    );
    let step = &run.steps[0];
    assert_eq!((step.start_t, step.end_t), (1002, Some(1546)));
    assert_eq!(
        step.pages,
        [PageHit {
            name: "Timetable".into(),
            status: "200".into(),
            ok: true,
            ms: Some(120)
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
    assert_eq!((run.kind, run.quiet), (RunKind::User, false));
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
    assert_eq!((sweep.kind, sweep.quiet), (RunKind::Background, false));
    assert!(cut.quiet);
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
        {"ev":"start","flow":"s3","msg":"sync.background start","src":"flow","step":"sync.background","t":3000}
        {"ev":"start","flow":"p3","msg":"sync.background.pages start","src":"flow","step":"sync.background.pages","t":3001}
        {"flow":"p3","msg":"response vtop.vitap.ac.in/vtop/processViewStudentAttendance 200 90ms","src":"rust.network","t":3100}
        {"flow":"p3","ms":100,"msg":"done","outcome":"ok","src":"core.fetch_attendance","t":3105}
        {"ev":"done","flow":"p3","ms":"110","msg":"sync.background.pages done","outcome":"ok","src":"flow","step":"sync.background.pages","t":3110}
        {"flow":"s3","msg":"background done","notified":"0","src":"sync","t":3200}
        {"ev":"done","flow":"s3","ms":"201","msg":"sync.background done","outcome":"ok","src":"flow","step":"sync.background","t":3201}
        "#,
        0,
    );
    let chains: Vec<String> = list.iter().map(chain).collect();
    assert_eq!(
        chains,
        [
            "Attendance Done → Nothing new Done",
            "Attendance Done → 2 changes notified Done",
            "Background sync (OTP auto-fill isn't set up) Skipped"
        ]
    );
    // Quiet: found nothing new, or never asked VTOP; a notified change is news.
    let looks: Vec<(RunTrigger, RunKind, bool)> = list
        .iter()
        .map(|run| (run.trigger, run.kind, run.quiet))
        .collect();
    assert_eq!(
        looks,
        [
            (RunTrigger::Automatic, RunKind::Background, true),
            (RunTrigger::Automatic, RunKind::Background, false),
            (RunTrigger::Automatic, RunKind::Background, true),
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
fn groups_flows_newest_first() {
    let lines = parse(SAMPLE);
    let flows: Vec<FlowSummary> = group_flows(&lines)
        .iter()
        .map(|flow| flow.summary(0))
        .collect();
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
}

#[test]
fn marks_kotlin_lines_and_route_lines() {
    let lines = parse(
        r#"
        {"flow":"k","msg":"refreshing","origin":"kotlin","src":"ui.marks","t":1,"trigger":"pull"}
        {"flow":"k","msg":"refreshing","src":"ui.marks","t":2}
        {"flow":"k","msg":"route used","route":"proxy","src":"rust.route","t":3}
        {"flow":"k","msg":"route failed: proxy","route":"proxy","src":"rust.route","t":4}
        "#,
    );
    let seen: Vec<(LogOrigin, bool, usize)> = lines
        .iter()
        .map(|line| (line.origin, line.route, line.fields.len()))
        .collect();
    // The mark is read off, not kept as a field.
    assert_eq!(
        seen,
        [
            (LogOrigin::Kotlin, false, 1),
            (LogOrigin::Rust, false, 0),
            (LogOrigin::Rust, true, 1),
            (LogOrigin::Rust, true, 1),
        ]
    );
}

// A slow fetch that fell back, a quick cached open, a failure, one cut off and one running.
const FLOWS: &str = r#"
    {"ev":"start","flow":"slow","msg":"marks.refresh start","origin":"kotlin","src":"flow","step":"marks.refresh","t":1000}
    {"flow":"slow","msg":"route failed: proxy","route":"proxy","src":"rust.route","t":1100,"l":"warn"}
    {"flow":"slow","msg":"route used","route":"direct","src":"rust.route","t":3900}
    {"ev":"done","flow":"slow","ms":"3000","msg":"marks.refresh done","origin":"kotlin","outcome":"ok","src":"flow","step":"marks.refresh","t":4000}
    {"ev":"start","flow":"quick","msg":"inbox.open start","origin":"kotlin","src":"flow","step":"inbox.open","t":5000}
    {"ev":"done","flow":"quick","ms":"40","msg":"inbox.open done","origin":"kotlin","outcome":"ok","src":"flow","step":"inbox.open","t":5040}
    {"ev":"start","flow":"bad","msg":"exams.refresh start","origin":"kotlin","src":"flow","step":"exams.refresh","t":6000}
    {"flow":"bad","msg":"route used","route":"direct","src":"rust.route","t":6100}
    {"ev":"failed","flow":"bad","l":"warn","ms":"2500","msg":"exams.refresh failed: VtopDown","origin":"kotlin","outcome":"VtopDown","src":"flow","step":"exams.refresh","t":8500}
    {"ev":"start","flow":"gone","msg":"grades.refresh start","origin":"kotlin","src":"flow","step":"grades.refresh","t":500}
    {"ev":"start","flow":"live","msg":"grades.refresh start","origin":"kotlin","src":"flow","step":"grades.refresh","t":9000}
    {"ev":"cancel","flow":"live","msg":"waiting","src":"core.fetch_grades","t":9100}
"#;

#[test]
fn summaries_carry_route_state_and_slow() {
    let flows = group_flows(&parse(FLOWS));
    let seen: Vec<_> = flows
        .iter()
        .map(|flow| {
            let s = flow.summary(800);
            (flow.id.as_str(), s.route, s.fallback, s.state, s.slow)
        })
        .collect();
    let direct = || Some("Direct".to_string());
    assert_eq!(
        seen,
        [
            ("live", None, None, FlowState::Running, false),
            ("gone", None, None, FlowState::CutOff, false),
            ("bad", direct(), None, FlowState::Failed, true),
            ("quick", None, None, FlowState::Done, false),
            (
                "slow",
                direct(),
                Some("Data saver failed — switched to Direct".into()),
                FlowState::Done,
                true
            ),
        ]
    );
}

#[test]
fn lists_flows_by_filter_with_counts() {
    let flows = group_flows(&parse(FLOWS));
    let ids = |list: &FlowList| list.flows.iter().map(|f| f.id.clone()).collect::<Vec<_>>();
    let cases: [(FlowFilter, LogLevel, &str, &[&str]); 6] = [
        (
            FlowFilter::Any,
            LogLevel::Trace,
            "",
            &["live", "gone", "bad", "quick", "slow"],
        ),
        (FlowFilter::Failed, LogLevel::Trace, "", &["bad"]),
        (FlowFilter::Running, LogLevel::Trace, "", &["live"]),
        (FlowFilter::Slow, LogLevel::Trace, "", &["bad", "slow"]),
        (FlowFilter::Any, LogLevel::Warn, "", &["bad", "slow"]),
        (FlowFilter::Slow, LogLevel::Trace, "inbox", &[]),
    ];
    for (filter, min, text, want) in cases {
        assert_eq!(
            ids(&list_flows(&flows, min, text, filter, 800)),
            want,
            "{filter:?} {min:?} {text:?}"
        );
    }
    // Counts follow the level and text, never the filter picked.
    let list = list_flows(&flows, LogLevel::Warn, "", FlowFilter::Running, 800);
    assert_eq!(
        (
            list.total,
            list.failed,
            list.running,
            list.slow,
            list.slow_ms
        ),
        (5, 1, 0, 2, SLOW_MS)
    );
    assert!(list.flows.is_empty());
}

#[test]
fn flow_detail_filters_lines_but_ticks_every_line() {
    let flow = group_flows(&parse(FLOWS))
        .into_iter()
        .find(|flow| flow.id == "slow")
        .unwrap();
    let srcs = |detail: &FlowDetail| detail.lines.iter().map(|l| l.t).collect::<Vec<_>>();
    let cases: [(LineSource, LogLevel, &str, &[i64]); 5] = [
        (
            LineSource::Both,
            LogLevel::Trace,
            "",
            &[1000, 1100, 3900, 4000],
        ),
        (LineSource::Kotlin, LogLevel::Trace, "", &[1000, 4000]),
        (LineSource::Rust, LogLevel::Trace, "", &[1100, 3900]),
        (LineSource::Rust, LogLevel::Warn, "", &[1100]),
        (LineSource::Both, LogLevel::Trace, "direct", &[3900]),
    ];
    for (source, min, text, want) in cases {
        let detail = flow_detail(flow.clone(), min, text, source, 0);
        assert_eq!(srcs(&detail), want, "{source:?} {min:?} {text:?}");
        assert_eq!(detail.ticks.len(), 4);
    }
    let detail = flow_detail(flow, LogLevel::Error, "", LineSource::Both, 0);
    let ticks: Vec<(i64, LogLevel, bool)> = detail
        .ticks
        .iter()
        .map(|tick| (tick.offset_ms, tick.level, tick.route))
        .collect();
    assert_eq!(
        ticks,
        [
            (0, LogLevel::Info, false),
            (100, LogLevel::Warn, true),
            (2900, LogLevel::Info, true),
            (3000, LogLevel::Info, false),
        ]
    );
}

#[test]
fn vitian_fetch_shows_as_done_with_vitian_route_hits_and_fallback() {
    let raw = r#"
{"t":1000,"l":"INFO","src":"flow","flow":"v1","msg":"attendance.refresh start","ev":"start","step":"attendance.refresh","origin":"kotlin"}
{"t":1010,"l":"INFO","src":"core.fetch_attendance","flow":"v1","msg":"start"}
{"t":1040,"l":"INFO","src":"core.fetch_attendance","flow":"v1","msg":"vtop expired: asking vitian","reason":"session_expired"}
{"t":1080,"l":"INFO","src":"rust.network","flow":"v1","msg":"response mobileapp.vitap.ac.in/api/vitian/attendanceView 200 1200B 40ms"}
{"t":1090,"l":"INFO","src":"rust.network","flow":"v1","msg":"response mobileapp.vitap.ac.in/api/vitian/studentRegisteredCourse 200 900B 15ms"}
{"t":1095,"l":"INFO","src":"core.fetch_attendance","flow":"v1","msg":"page fetched from vitian","source":"vitian","spec":"attendance"}
{"t":1100,"l":"INFO","src":"core.fetch_attendance","flow":"v1","msg":"done","ms":90,"outcome":"ok"}
{"t":1105,"l":"INFO","src":"flow","flow":"v1","msg":"attendance.refresh done","ev":"done","step":"attendance.refresh","ms":"105","outcome":"ok","origin":"kotlin"}
"#;
    let lines = parse(raw);
    assert!(
        lines
            .iter()
            .any(|l| l.msg == VITIAN_FROM_EXPIRED && l.route)
    );
    assert!(lines.iter().any(|l| l.msg == VITIAN_USED && l.route));

    let flows = group_flows(&lines);
    let summary = flows[0].summary(0);
    assert_eq!(summary.route.as_deref(), Some("VITian"));
    assert_eq!(summary.route_kind, None);
    assert_eq!(summary.source, Some(DataSource::Vitian));
    assert_eq!(
        summary.fallback.as_deref(),
        Some("VTOP expired — used VITian")
    );

    let runs = runs_of(&flows, 0);
    assert_eq!(runs.len(), 1);
    let run = &runs[0];
    assert_eq!(run.route.as_deref(), Some("VITian"));
    assert_eq!(run.source, Some(DataSource::Vitian));
    assert_eq!(run.fallback.as_deref(), Some("VTOP expired — used VITian"));
    assert_eq!(run.steps.len(), 1);
    assert_eq!(run.steps[0].state, StepState::Done);
    let hit_names: Vec<&str> = run.steps[0].pages.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(hit_names, ["VITian attendance", "VITian courses"]);
}

#[test]
fn vitian_outage_fallback_and_direct_vitian_fetch_are_distinguished() {
    let outage = parse(
        r#"
{"t":100,"l":"INFO","src":"core.fetch_marks","flow":"o1","msg":"vtop failed: asking vitian","error":"VtopUnavailable"}
{"t":140,"l":"INFO","src":"rust.network","flow":"o1","msg":"response mobileapp.vitap.ac.in/api/vitian/activeSemMarkView 200 500B 35ms"}
{"t":150,"l":"INFO","src":"core.fetch_marks","flow":"o1","msg":"page fetched from vitian","source":"vitian","spec":"marks"}
"#,
    );
    assert_eq!(route_of(&outage).as_deref(), Some("VITian"));
    assert_eq!(source_of(&outage), Some(DataSource::Vitian));
    assert_eq!(
        fallback_of(&outage).as_deref(),
        Some("VTOP failed — switched to VITian")
    );

    let direct_vitian = parse(
        r#"
{"t":200,"l":"INFO","src":"rust.network","flow":"d1","msg":"response mobileapp.vitap.ac.in/api/vitian/examScheduleView 200 600B 30ms"}
{"t":210,"l":"INFO","src":"core.fetch_exams","flow":"d1","msg":"page fetched from vitian","source":"vitian","spec":"exam_schedule"}
"#,
    );
    assert_eq!(route_of(&direct_vitian).as_deref(), Some("VITian"));
    assert_eq!(source_of(&direct_vitian), Some(DataSource::Vitian));
    assert_eq!(fallback_of(&direct_vitian), None);
}

#[test]
fn vitian_expired_401_fallback_reports_expiry_not_vitian_used() {
    let raw = r#"
{"t":1000,"l":"INFO","src":"flow","flow":"e1","msg":"timetable.refresh start","ev":"start","step":"timetable.refresh","origin":"kotlin"}
{"t":1010,"l":"INFO","src":"core.fetch_timetable","flow":"e1","msg":"start"}
{"t":1020,"l":"INFO","src":"rust.network","flow":"e1","msg":"response vtop.vitap.ac.in/vtop/processViewTimeTable 404 100B 1600ms"}
{"t":1030,"l":"INFO","src":"core.fetch_timetable","flow":"e1","msg":"vtop expired: asking vitian","reason":"session_expired"}
{"t":1040,"l":"INFO","src":"rust.network","flow":"e1","msg":"response mobileapp.vitap.ac.in/api/vitian/studentRegisteredCourse 401 42B 600ms"}
{"t":1045,"l":"WARN","src":"core.fetch_timetable","flow":"e1","msg":"vitian session expired","spec":"timetable"}
{"t":1050,"l":"INFO","src":"core.fetch_timetable","flow":"e1","msg":"route used","route":"proxy"}
{"t":1060,"l":"INFO","src":"rust.network","flow":"e1","msg":"response vtop.vitap.ac.in/vtop/processViewTimeTable 200 1200B 850ms"}
{"t":1070,"l":"INFO","src":"core.fetch_timetable","flow":"e1","msg":"done","ms":70,"outcome":"ok"}
{"t":1075,"l":"INFO","src":"flow","flow":"e1","msg":"timetable.refresh done","ev":"done","step":"timetable.refresh","ms":"75","outcome":"ok","origin":"kotlin"}
"#;
    let lines = parse(raw);
    assert!(lines.iter().any(|l| l.msg == VITIAN_EXPIRED && l.route));

    let flows = group_flows(&lines);
    let summary = flows[0].summary(0);
    assert_eq!(summary.route.as_deref(), Some("Data saver"));
    assert_eq!(summary.source, Some(DataSource::Vtop));
    assert_eq!(
        summary.fallback.as_deref(),
        Some("VITian expired — fell back to VTOP")
    );

    let runs = runs_of(&flows, 0);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].route.as_deref(), Some("Data saver"));
    assert_eq!(runs[0].source, Some(DataSource::Vtop));
    assert_eq!(
        runs[0].fallback.as_deref(),
        Some("VITian expired — fell back to VTOP")
    );

    // Even if VTOP never logged a subsequent route, a 401 from VITian must not label the route "VITian".
    let only_401 = parse(
        r#"
{"t":200,"l":"INFO","src":"core.fetch_marks","flow":"e2","msg":"vtop expired: asking vitian","reason":"session_expired"}
{"t":210,"l":"INFO","src":"rust.network","flow":"e2","msg":"response mobileapp.vitap.ac.in/api/vitian/activeSemMarkView 401 42B 100ms"}
{"t":215,"l":"WARN","src":"core.fetch_marks","flow":"e2","msg":"vitian session expired","spec":"marks"}
"#,
    );
    assert_eq!(route_of(&only_401), None);
    assert_eq!(source_of(&only_401), None);
    assert_eq!(
        fallback_of(&only_401).as_deref(),
        Some("VITian expired — fell back to VTOP")
    );
}
