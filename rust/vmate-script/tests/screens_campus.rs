//! Mounts every Campus screen, Semester Wrapped, and all 6 Luau themes inside the real
//! `ScreenHost` / `build_theme` engine to prove strict `ui_ir` lowering, budget compliance,
//! and diff roundtrips.

use std::collections::BTreeMap;

use serde_json::{Value as Json, json};
use vmate_domain::ui_ir::{AnimSource, ThemeEnv, UiAction, UiEvent, UiFrame, validate_frame};
use vmate_script::ui::{
    ScreenCtx, ScreenHost, apply_frame, build_theme, install_ui_globals, list_theme_meta,
};
use vmate_script::{Capabilities, FixedClock, PackSource, TracingSink, Vm, VmProfile};

fn full_pack() -> PackSource {
    let mut pack = PackSource::default();
    for (path, src) in [
        (
            "shared/attendance.luau",
            include_str!("../../../scripts/shared/attendance.luau"),
        ),
        (
            "shared/marks.luau",
            include_str!("../../../scripts/shared/marks.luau"),
        ),
        (
            "shared/gpa.luau",
            include_str!("../../../scripts/shared/gpa.luau"),
        ),
        (
            "shared/timetable.luau",
            include_str!("../../../scripts/shared/timetable.luau"),
        ),
        (
            "screens/profile.luau",
            include_str!("../../../scripts/screens/profile.luau"),
        ),
        (
            "screens/faculty.luau",
            include_str!("../../../scripts/screens/faculty.luau"),
        ),
        (
            "screens/biometric.luau",
            include_str!("../../../scripts/screens/biometric.luau"),
        ),
        (
            "screens/outings.luau",
            include_str!("../../../scripts/screens/outings.luau"),
        ),
        (
            "screens/coursepage.luau",
            include_str!("../../../scripts/screens/coursepage.luau"),
        ),
        (
            "screens/mentor.luau",
            include_str!("../../../scripts/screens/mentor.luau"),
        ),
        (
            "wrapped/semester.luau",
            include_str!("../../../scripts/wrapped/semester.luau"),
        ),
        (
            "themes/nothing.luau",
            include_str!("../../../scripts/themes/nothing.luau"),
        ),
        (
            "themes/cyberpunk.luau",
            include_str!("../../../scripts/themes/cyberpunk.luau"),
        ),
        (
            "themes/holiday.luau",
            include_str!("../../../scripts/themes/holiday.luau"),
        ),
        (
            "themes/liquidglass.luau",
            include_str!("../../../scripts/themes/liquidglass.luau"),
        ),
        (
            "themes/notebook.luau",
            include_str!("../../../scripts/themes/notebook.luau"),
        ),
        (
            "themes/retropixel.luau",
            include_str!("../../../scripts/themes/retropixel.luau"),
        ),
    ] {
        pack.insert(path, src).unwrap();
    }
    pack
}

fn ready(data: Json) -> Json {
    json!({
        "status": "ready",
        "data": data,
        "updated_at": 1_750_000_000_000_i64,
        "refreshing": false,
    })
}

fn loading() -> Json {
    json!({ "status": "loading" })
}

fn failed() -> Json {
    json!({ "status": "failed", "message": "Network offline" })
}

fn base_ctx(pages: BTreeMap<String, Json>) -> ScreenCtx {
    ScreenCtx {
        analytics: BTreeMap::new(),
        item: None,
        semester: Some("AP2025264".into()),
        now_ms: 1_750_000_000_000,
        today: 20_310,
        pages,
        settings: BTreeMap::new(),
        insights: true,
        demo: false,
    }
}

fn mount_and_check(path: &str, ctx: &ScreenCtx) -> (ScreenHost, UiFrame) {
    let mut host = ScreenHost::from_pack(full_pack(), FixedClock(ctx.now_ms), None).unwrap();
    let (_meta, frame) = host.mount(1, path, ctx).unwrap();
    validate_frame(&frame).unwrap();
    (host, frame)
}

#[test]
fn all_six_luau_themes_lower_and_validate() {
    let vm = Vm::with_setup(
        VmProfile::Ui,
        FixedClock(1_750_000_000_000),
        Capabilities::default(),
        full_pack(),
        TracingSink::default(),
        |lua| install_ui_globals(lua, None),
    )
    .unwrap();
    let paths = [
        "themes/nothing.luau",
        "themes/cyberpunk.luau",
        "themes/holiday.luau",
        "themes/liquidglass.luau",
        "themes/notebook.luau",
        "themes/retropixel.luau",
    ];
    let metas = list_theme_meta(&vm, paths).unwrap();
    assert_eq!(metas.len(), 6);
    for (path, meta) in paths.iter().zip(metas.iter()) {
        for (dark, pure_black, reduced_motion) in [
            (false, false, false),
            (true, false, false),
            (true, true, false),
            (false, false, true),
        ] {
            let env = ThemeEnv {
                dark,
                pure_black,
                reduced_motion,
            };
            let recipe = build_theme(&vm, path, &[], env).unwrap();
            assert_eq!(recipe.id, meta.id);
            let atmosphere = recipe.atmosphere.as_ref();
            // A black screen stays black, and reduced motion leaves out the clock's animations.
            assert_eq!(atmosphere.is_none(), pure_black, "{path} {env:?}");
            let timed = atmosphere
                .into_iter()
                .flat_map(|a| &a.layers)
                .flat_map(|layer| &layer.anims)
                .any(|anim| matches!(anim.source, AnimSource::Time { .. }));
            assert!(
                !(timed && reduced_motion),
                "{path} moves with motion reduced"
            );
        }
    }
}

#[test]
fn campus_screens_mount_in_loading_failed_and_ready_states() {
    let profile: Json = serde_json::from_str(include_str!(
        "../../vtop-proto/tests/fixtures/profile.expected.json"
    ))
    .unwrap();
    let faculty: Json = serde_json::from_str(include_str!(
        "../../vtop-proto/tests/fixtures/faculty_directory.expected.json"
    ))
    .unwrap();
    let biometric: Json = serde_json::from_str(include_str!(
        "../../vtop-proto/tests/fixtures/biometric.expected.json"
    ))
    .unwrap();
    let mentor: Json = serde_json::from_str(include_str!(
        "../../vtop-proto/tests/fixtures/mentor.expected.json"
    ))
    .unwrap();

    let cases: [(&str, &str, Json); 6] = [
        ("screens/profile.luau", "profile", profile),
        ("screens/faculty.luau", "faculty", faculty),
        ("screens/biometric.luau", "biometric", biometric),
        ("screens/mentor.luau", "mentor", mentor),
        (
            "screens/coursepage.luau",
            "coursepage",
            json!({
                "courses": [
                    {
                        "code": "CSE2001",
                        "title": "Data Structures",
                        "course_type": "ETH",
                        "slot": "A1+TA1",
                        "faculty": "Dr. Ada Lovelace",
                        "class_id": "AP20252640001"
                    }
                ]
            }),
        ),
        (
            "screens/outings.luau",
            "general_outing",
            json!({
                "student": {
                    "hostel_block": "MH-2",
                    "room_number": "402",
                    "parent_contact_number": "9999999999"
                },
                "notice": "",
                "records": [
                    {
                        "serial": "1",
                        "place": "Vijayawada",
                        "purpose": "Personal",
                        "from_date": "18-Aug-2026",
                        "from_time": "10:00",
                        "to_date": "18-Aug-2026",
                        "to_time": "18:00",
                        "status": "Approved",
                        "pass_id": "P100",
                        "cancel_id": ""
                    }
                ],
                "out_hours": [8, 9, 10, 11, 12],
                "in_hours": [16, 17, 18, 19],
                "place_max_length": 50,
                "purpose_max_length": 100,
                "max_days_ahead": 14,
                "max_days_away": 5
            }),
        ),
    ];

    for (path, page_key, data) in cases {
        for state in [loading(), failed(), ready(data)] {
            let mut pages = BTreeMap::new();
            pages.insert(page_key.to_owned(), state);
            if path == "screens/outings.luau" {
                pages.insert("weekend_outing".into(), loading());
                pages.insert("vacation_outing".into(), loading());
            }
            let ctx = base_ctx(pages);
            let (mut host, frame) = mount_and_check(path, &ctx);
            let saved = host.export_state_json().unwrap();
            let (_meta, restored) = host.remount_with_state(&saved, &ctx).unwrap();
            validate_frame(&restored).unwrap();
            assert_eq!(frame.root, restored.root);
        }
    }
}

#[test]
fn wrapped_screen_renders_and_switches_slides() {
    let attendance: Json = serde_json::from_str(include_str!(
        "../../vtop-proto/tests/fixtures/attendance.expected.json"
    ))
    .unwrap();
    let marks: Json = serde_json::from_str(include_str!(
        "../../vtop-proto/tests/fixtures/marks.expected.json"
    ))
    .unwrap();
    let grades: Json = serde_json::from_str(include_str!(
        "../../vtop-proto/tests/fixtures/grade_view.expected.json"
    ))
    .unwrap();
    let history: Json = serde_json::from_str(include_str!(
        "../../vtop-proto/tests/fixtures/grade_history.expected.json"
    ))
    .unwrap();
    let timetable: Json = serde_json::from_str(include_str!(
        "../../vtop-proto/tests/fixtures/timetable.expected.json"
    ))
    .unwrap();

    let mut pages = BTreeMap::new();
    pages.insert("attendance".into(), ready(attendance));
    pages.insert("marks".into(), ready(marks));
    pages.insert("grades".into(), ready(grades));
    pages.insert("grade_history".into(), ready(history));
    pages.insert("timetable".into(), ready(timetable));
    let ctx = base_ctx(pages);

    let (mut host, mut frame) = mount_and_check("wrapped/semester.luau", &ctx);
    for slide in ["attendance", "marks", "grades", "schedule", "overview"] {
        let (patch, effects) = host
            .dispatch(
                UiEvent::Select {
                    action: UiAction {
                        name: "slide".into(),
                        arg: None,
                    },
                    id: slide.into(),
                },
                &ctx,
            )
            .unwrap();
        assert!(effects.is_empty());
        if let Some(patch) = patch {
            frame = apply_frame(&frame, &patch).unwrap();
            validate_frame(&frame).unwrap();
        }
    }
}
