use std::fs;
use std::path::Path;

use mlua::Result;
use serde_json::{Value, json};
use vmate_domain::ui_ir::{UiEvent, UiFrame, UiNode, UiNodeKind, UiOp, validate_frame};
use vmate_script::protocol::{Args, RawPayload, VtopPageMachine, install_protocol_globals};
use vmate_script::ui::{ScreenCtx, ScreenHost, apply_frame, diff_frames};
use vmate_script::{Capabilities, FixedClock, PackSource, TracingSink, Vm, VmProfile};
use vtop_proto::{parser::attendance::parse_attendance, types::AttendanceData};

fn pack() -> Result<PackSource> {
    let mut pack = PackSource::default();
    pack.insert(
        "shared/attendance.luau",
        include_str!("../../../scripts/shared/attendance.luau"),
    )?;
    Ok(pack)
}

#[test]
fn attendance_matches_rust_on_original_and_trimmed_fixtures() -> Result<()> {
    const SEM: &str = "AP2026272";
    const NOW: u64 = 1_700_000_000;
    let vm = Vm::with_setup(
        VmProfile::Worker,
        FixedClock(NOW as i64 * 1000),
        Capabilities::default(),
        pack()?,
        TracingSink::default(),
        |lua| install_protocol_globals(lua, false),
    )?;
    let page = VtopPageMachine::new(
        vm,
        include_str!("../../../scripts/vtop/attendance.luau"),
        Some(SEM),
        &Args::new(),
        "token".into(),
        "student".into(),
    )?;
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../vtop-proto/tests/fixtures");
    for dir in [&fixtures, &fixtures.join("trimmed")] {
        let mut checked = 0;
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.extension().is_none_or(|ext| ext != "html")
                || !path
                    .file_stem()
                    .unwrap()
                    .to_string_lossy()
                    .contains("attendance")
            {
                continue;
            }
            let html = fs::read_to_string(&path)?;
            let expected = parse_attendance(&html, SEM, NOW);
            let data = page.parse_raw(&RawPayload::Single(html), &Args::new())?;
            assert_eq!(
                page.is_empty(&data)?,
                expected.records.is_empty(),
                "{path:?}"
            );
            let parsed: AttendanceData = serde_json::from_value(data.clone()).unwrap();
            // AttendanceData has no PartialEq. Compare every wire field before and after decoding.
            let expected = serde_json::to_value(expected).unwrap();
            assert_eq!(data, expected, "{path:?}");
            assert_eq!(serde_json::to_value(parsed).unwrap(), expected, "{path:?}");
            checked += 1;
        }
        assert!(checked > 0, "no attendance fixtures in {dir:?}");
    }
    Ok(())
}

fn nodes(frame: &UiFrame) -> impl Iterator<Item = &UiNode> {
    frame.ops.iter().filter_map(|op| match op {
        UiOp::Put { node, .. } => Some(node),
        _ => None,
    })
}

fn kinds(frame: &UiFrame) -> impl Iterator<Item = &UiNodeKind> {
    nodes(frame).map(|node| &node.kind)
}

fn advance(host: &ScreenHost, prev: &UiFrame, patch: Option<UiFrame>) -> Result<UiFrame> {
    let patch = patch.unwrap();
    validate_frame(&patch).unwrap();
    let full = host.resync();
    validate_frame(&full).unwrap();
    assert_eq!(patch, diff_frames(prev, &full, full.mount_id, full.rev));
    assert_eq!(apply_frame(prev, &patch)?, full);
    Ok(full)
}

#[test]
fn attendance_demo_insights_and_course_projection() -> Result<()> {
    let mut pack = pack()?;
    pack.insert(
        "screens/attendance.luau",
        include_str!("../../../scripts/screens/attendance.luau"),
    )?;
    let mut host = ScreenHost::from_pack(pack, FixedClock(0), None)?;
    let demo: Value =
        serde_json::from_str(include_str!("../../../backend/guides/demo.json")).unwrap();
    let data = &demo["pages"]["attendance@AP2025264"];
    let mut ctx = ScreenCtx {
        demo: true,
        semester: Some(data["semester_id"].as_str().unwrap().into()),
        insights: true,
        ..ScreenCtx::default()
    };
    let (meta, loading) = host.mount(1, "screens/attendance", &ctx)?;
    assert_eq!(meta.id, "attendance");
    assert_eq!(host.pages()?, ["attendance"]);
    validate_frame(&loading).unwrap();
    ctx.pages.insert(
        "attendance".into(),
        json!({
            "status":"ready", "data":data, "updated_at":data["update_time"], "refreshing":false
        }),
    );
    let update = host.update_ctx(&ctx)?;
    let ready = advance(&host, &loading, update)?;
    let advice = |frame: &UiFrame| {
        kinds(frame).any(
            |kind| matches!(kind, UiNodeKind::Text { text, .. } if text.starts_with("Can skip ")),
        )
    };
    assert!(!advice(&ready));
    ctx.settings.insert("show_skip_advice".into(), true.into());
    let update = host.update_ctx(&ctx)?;
    let insights = advance(&host, &ready, update)?;
    assert!(advice(&insights));
    assert!(!kinds(&insights).any(|kind| matches!(kind, UiNodeKind::Hero { .. })));
    assert!(kinds(&insights).any(|kind| matches!(kind, UiNodeKind::Badge { status: true, .. })));

    let tap = |name: &str, arg: Option<&str>| UiEvent::Action {
        action: vmate_domain::ui_ir::UiAction {
            name: name.into(),
            arg: arg.map(str::to_owned),
        },
    };
    ctx.analytics.insert(
        "plan.ECE2015.theory".into(),
        json!({
            "unposted":0, "upcoming":2, "until":null, "must_attend":1, "can_miss":1,
            "days":[{"day":20789,"classes":1},{"day":20798,"classes":1}], "best_percent":77.2
        }),
    );
    let patch = host.update_ctx(&ctx)?;
    let mut insights = advance(&host, &insights, patch)?;
    for (name, arg) in [
        ("planner", None),
        ("pick_day", Some("20789")),
        ("calendar", None),
        ("close", None),
    ] {
        let (patch, _) = host.dispatch(tap(name, arg), &ctx)?;
        insights = advance(&host, &insights, patch)?;
        match name {
            "planner" => assert!(kinds(&insights).any(|k| matches!(
                k,
                UiNodeKind::ChoiceChip {
                    selected: false,
                    ..
                }
            ))),
            "pick_day" => assert!(
                kinds(&insights)
                    .any(|k| matches!(k, UiNodeKind::ChoiceChip { selected: true, .. }))
            ),
            "calendar" => {
                assert!(kinds(&insights).any(|k| matches!(k, UiNodeKind::DayGrid { .. })))
            }
            _ => assert!(!kinds(&insights).any(|k| matches!(k, UiNodeKind::Sheet { .. }))),
        }
    }

    // Computer Architecture has 42 of 55 classes in the demo.
    let action = nodes(&insights)
        .find_map(|node| {
            let action = node.frame.as_ref()?.on_press.as_ref()?;
            (action.arg.as_deref() == Some("ECE2015.theory")).then(|| action.clone())
        })
        .unwrap();
    let (patch, effects) = host.dispatch(UiEvent::Action { action }, &ctx)?;
    assert!(
        matches!(effects.as_slice(), [vmate_domain::ui_ir::HostEffect::WatchPage {page,..}] if page == "attendance_detail")
    );
    let mut sheet = advance(&host, &insights, patch)?;
    assert!(kinds(&sheet).any(
        |kind| matches!(kind, UiNodeKind::Text { text, .. } if text == "Computer Architecture")
    ));
    // Semester-end plans and a clean history have no cutoff or last absence.
    ctx.pages.insert("attendance_detail".into(), json!({"status":"ready","data":{
        "key":"ECE2015.theory","present":42,"absent":0,"on_duty":0,"streak":42,
        "update_time":100,"last_missed":null,"classes":[],
        "plans":[{"until":null,"upcoming":8,"unposted":0,"attended":42,"held":55,"days":[],"best_percent":79.4}]
    }}));
    let patch = host.update_ctx(&ctx)?;
    sheet = advance(&host, &sheet, patch)?;
    assert!(
        kinds(&sheet).any(|kind| matches!(kind, UiNodeKind::Text { text, .. } if text == "Missed"))
    );
    for (step, projected) in [("Attend", "43 of 56"), ("Skip", "43 of 57")] {
        let action = kinds(&sheet)
            .find_map(|kind| match kind {
                UiNodeKind::Stepper {
                    label,
                    value: 0,
                    on_change,
                    ..
                } if label == step => Some(on_change.clone()),
                _ => None,
            })
            .unwrap();
        let (patch, effects) = host.dispatch(UiEvent::Number { action, value: 1.0 }, &ctx)?;
        assert!(effects.is_empty());
        sheet = advance(&host, &sheet, patch)?;
        assert!(kinds(&sheet).any(
            |kind| matches!(kind, UiNodeKind::Stepper { label, value: 1, .. } if label == step)
        ));
        assert!(
            kinds(&sheet)
                .any(|kind| matches!(kind, UiNodeKind::Text { text, .. } if text == projected))
        );
    }
    ctx.insights = false;
    let update = host.update_ctx(&ctx)?;
    let plain = advance(&host, &sheet, update)?;
    assert!(!advice(&plain));
    assert!(kinds(&plain).any(|kind| matches!(kind, UiNodeKind::Sheet { .. })));
    assert!(!kinds(&plain).any(|kind| matches!(
        kind,
        UiNodeKind::Stepper { .. }
            | UiNodeKind::ProgressBar {
                threshold: Some(_),
                ..
            }
    )));
    Ok(())
}
