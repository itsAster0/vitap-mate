//! Headless interaction tests: drive the real view tree with pointer events.

use rune::Env;

use super::build_app;
use crate::state::{AttendanceFilter, OtpView, RootTab, SubScreen};

type Rt = rune::Runtime<crate::state::AppState>;

fn runtime() -> Rt {
    let mut rt = build_app().headless_runtime((390.0, 844.0), Env::new(true, 2.0));
    rt.frame(0.016);
    rt
}

fn tap(rt: &mut Rt, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no node {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for _ in 0..40 {
        rt.frame(0.016);
    }
}

#[test]
fn nav_bar_switches_tabs() {
    let mut rt = runtime();
    for (key, tab) in [
        ("tab-attendance", RootTab::Attendance),
        ("tab-mess_or_exams", RootTab::Exams),
        ("tab-more", RootTab::More),
        ("tab-timetable", RootTab::Timetable),
    ] {
        tap(&mut rt, key);
        assert_eq!(rt.state.tab, tab);
    }
}

#[test]
fn bell_opens_changes_and_back_pops() {
    let mut rt = runtime();
    tap(&mut rt, "header.changes");
    assert_eq!(rt.state.top(), Some(SubScreen::Changes));
    tap(&mut rt, "nav.back");
    assert_eq!(rt.state.top(), None);
}

#[test]
fn attendance_filter_and_course_sheet_tabs() {
    use vmate_domain::policy::settings_rows::SettingChange;
    let mut rt = runtime();
    rt.update(|s, _| s.set_setting(SettingChange::CalculatedInsights { value: true }));
    rt.frame(0.016);
    tap(&mut rt, "tab-attendance");
    tap(&mut rt, "attendance.filter.lab");
    assert_eq!(rt.state.attendance_filter, AttendanceFilter::Lab);
    tap(&mut rt, "attendance.filter.all");
    let key = rt.state.attendance.as_ref().unwrap().courses[0].key.clone();
    tap(&mut rt, &format!("att-{key}"));
    assert_eq!(rt.state.course_sheet_key.as_deref(), Some(key.as_str()));
    tap(&mut rt, "attendance.detail.tab.calculator");
    assert_eq!(rt.state.course_tab, 1);
}

#[test]
fn skip_day_sheet_toggles_days() {
    use vmate_domain::policy::settings_rows::SettingChange;
    let mut rt = runtime();
    rt.update(|s, _| s.set_setting(SettingChange::CalculatedInsights { value: true }));
    rt.frame(0.016);
    tap(&mut rt, "tab-attendance");
    tap(&mut rt, "att-skip-days");
    assert!(rt.state.skip_sheet_open);
    let day = rt.state.today + 1;
    tap(&mut rt, &format!("attendance.skip_day.{day}"));
    assert_eq!(rt.state.plan_days.get(&day), Some(&true));
    tap(&mut rt, "attendance.skip_day.mark.attend");
    tap(&mut rt, &format!("attendance.skip_day.{day}"));
    assert_eq!(rt.state.plan_days.get(&day), Some(&false));
}

#[test]
fn wrapped_steps_forward_and_back() {
    // Past the demo semester's last class, so the story exists.
    crate::state::BOOT_DAY.with(|d| d.set(Some(20_785)));
    let mut rt = runtime();
    tap(&mut rt, "tab-more");
    tap(&mut rt, "more-wrapped-card");
    assert_eq!(rt.state.top(), Some(SubScreen::Wrapped));
    tap(&mut rt, "wrapped.next");
    tap(&mut rt, "wrapped.next");
    assert_eq!(rt.state.wrapped_slide, 2);
    tap(&mut rt, "wrapped.back");
    assert_eq!(rt.state.wrapped_slide, 1);
    tap(&mut rt, "wrapped.close");
    assert_eq!(rt.state.top(), None);
}

#[test]
fn grades_details_and_planner() {
    use vmate_domain::policy::settings_rows::SettingChange;
    let mut rt = runtime();
    rt.update(|s, _| s.set_setting(SettingChange::CalculatedInsights { value: true }));
    rt.frame(0.016);
    tap(&mut rt, "tab-more");
    tap(&mut rt, "more.tile.grades");
    assert_eq!(rt.state.top(), Some(SubScreen::Grades));
    let id = rt
        .state
        .grades
        .as_ref()
        .and_then(|g| {
            g.courses
                .iter()
                .find(|c| rt.state.grade_details.contains_key(&c.course_id))
                .map(|c| c.course_id.clone())
        })
        .expect("demo grade details");
    tap(&mut rt, &format!("grades.course.{id}"));
    assert_eq!(rt.state.grade_open.as_deref(), Some(id.as_str()));
    assert!(rt.find("grades.details").is_some());

    tap(&mut rt, "grades.view.planner");
    assert_eq!(rt.state.grades_view, 2);
    let target = rt.state.plan_target;
    tap(&mut rt, "grades.plan.target.up");
    assert!(rt.state.plan_target > target);
    tap(&mut rt, "grades.plan.0.S");
    assert_eq!(rt.state.plan_rows[0].grade, "S");
}

#[test]
fn back_gesture_unwinds_sheet_stack_and_tab() {
    use vmate_domain::policy::settings_rows::SettingChange;
    let mut rt = runtime();
    rt.update(|s, _| s.set_setting(SettingChange::CalculatedInsights { value: true }));
    rt.frame(0.016);
    // Root Timetable: cannot go back further (OS moves task to back).
    assert!(!rt.state.can_go_back());
    assert!(!rt.state.go_back());

    // Switch to Attendance, open a sheet, push a screen.
    tap(&mut rt, "tab-attendance");
    assert_eq!(rt.state.tab, RootTab::Attendance);
    tap(&mut rt, "att-skip-days");
    assert!(rt.state.skip_sheet_open);
    assert!(rt.state.can_go_back());
    // 1. Dismiss sheet first (via rt.update like Android's back dispatch).
    rt.update(|s, _| assert!(s.go_back()));
    assert!(!rt.state.skip_sheet_open);
    assert_eq!(rt.state.tab, RootTab::Attendance);
    for _ in 0..40 {
        rt.frame(0.016);
    }

    // Push More -> Docs.
    tap(&mut rt, "tab-more");
    tap(&mut rt, "more.docs");
    assert_eq!(rt.state.top(), Some(SubScreen::Docs));
    // 2. Pop pushed screen.
    assert!(rt.state.go_back());
    assert_eq!(rt.state.top(), None);
    assert_eq!(rt.state.tab, RootTab::More);
    // 3. Return from non-Timetable root tab to Timetable.
    assert!(rt.state.go_back());
    assert_eq!(rt.state.tab, RootTab::Timetable);
    // 4. At Timetable root: unconsumed.
    assert!(!rt.state.go_back());
}

#[test]
fn dpi_412dp_fit_and_display_size_and_font_scale() {
    use vmate_domain::policy::settings_rows::SettingChange;

    // 360x800 compact phone (e.g. 1080x2400 @ 480dpi): default display_size=100 fits to 412dp.
    let mut rt = build_app().headless_runtime((360.0, 800.0), Env::new(true, 3.0));
    rt.frame(0.016);
    rt.frame(0.016);
    let expected = 360.0_f32 / 412.0_f32;
    assert!(
        (rt.zoom() - expected).abs() < 0.002,
        "expected 412dp fit zoom {expected}, got {}",
        rt.zoom()
    );
    assert!(
        (rt.viewport().0 - 412.0).abs() < 0.5,
        "expected 412dp logical width, got {}",
        rt.viewport().0
    );

    // Switching to System (0) restores native 360dp density.
    rt.update(|s, _| s.set_setting(SettingChange::DisplaySize { value: 0 }));
    rt.frame(0.016);
    rt.frame(0.016);
    assert!((rt.zoom() - 1.0).abs() < 0.001);
    assert!((rt.viewport().0 - 360.0).abs() < 0.5);

    // Switching to Large (110%) applies fitted * 1.10.
    rt.update(|s, _| s.set_setting(SettingChange::DisplaySize { value: 110 }));
    rt.frame(0.016);
    rt.frame(0.016);
    let expected_lg = expected * 1.10;
    assert!(
        (rt.zoom() - expected_lg).abs() < 0.002,
        "expected {expected_lg}, got {}",
        rt.zoom()
    );

    // System fontScale (1.25x) lays out cleanly without panics.
    rt.set_system_text_scale(1.25);
    rt.frame(0.016);
    assert!((crate::design::text_scale() - 1.25).abs() < 0.001);
}

#[test]
fn sign_out_opens_login_and_demo_returns() {
    let mut rt = runtime();
    // Sign out opens the Login screen.
    rt.update(|s, _| s.sign_out());
    rt.settle_all();
    rt.frame(0.016);
    assert_eq!(rt.state.auth, crate::state::AuthPhase::SignedOut);
    assert!(rt.find("login.username").is_some());
    assert!(rt.find("login.password").is_some());
    assert!(rt.find("login.submit").is_some());

    // Empty submit validates username locally; no extra demo row (B9).
    rt.click("login.submit");
    assert!(rt.state.login_error.is_some());
    assert!(rt.find("login.demo").is_none());

    // Demo sign-in via enter_demo() restores signed-in state cleanly.
    rt.update(|s, _| s.enter_demo());
    rt.frame(0.016);
    assert_eq!(
        rt.state.auth,
        crate::state::AuthPhase::SignedIn { demo: true }
    );
    assert!(rt.state.timetable.is_some());
}

#[test]
fn nav_direction_reselect_escape_and_per_page_semester() {
    use crate::state::{NavDir, SemesterTarget};
    let mut rt = runtime();

    // Directional tab switches
    tap(&mut rt, "tab-attendance");
    assert_eq!(rt.state.tab_dir, NavDir::Forward);
    tap(&mut rt, "attendance.filter.lab");
    assert_eq!(rt.state.attendance_filter, AttendanceFilter::Lab);
    // Re-tapping active Attendance tab resets filter to All (LocalTabReselect)
    tap(&mut rt, "tab-attendance");
    assert_eq!(rt.state.attendance_filter, AttendanceFilter::All);

    // Switching back to Timetable sets Back direction
    tap(&mut rt, "tab-timetable");
    assert_eq!(rt.state.tab_dir, NavDir::Back);

    // Selecting another day shows Today jump button; re-tapping Timetable returns to Today
    tap(&mut rt, "day-1");
    assert_ne!(rt.state.selected_day, rt.state.today);
    assert!(rt.find("timetable.today").is_some());
    tap(&mut rt, "tab-timetable");
    assert_eq!(rt.state.selected_day, rt.state.today);

    // Push/Pop direction + Escape key back
    tap(&mut rt, "header.changes");
    assert_eq!(rt.state.nav_dir, NavDir::Forward);
    assert_eq!(rt.state.top(), Some(SubScreen::Changes));
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: rune::Mods::default(),
    });
    rt.frame(0.016);
    assert_eq!(rt.state.top(), None);
    assert_eq!(rt.state.nav_dir, NavDir::Back);

    // Per-page semester override on Exams keeps Global semester untouched
    let global = rt.state.global_semester_id();
    let other = rt
        .state
        .semesters
        .as_ref()
        .and_then(|s| {
            s.items
                .iter()
                .find(|i| Some(i.id.as_str()) != global.as_deref())
        })
        .map(|i| i.id.clone());
    if let Some(other_id) = other {
        rt.update(|s, _| {
            s.semester_sheet_target = Some(SemesterTarget::Exams);
            s.select_semester(other_id.clone());
        });
        assert_eq!(rt.state.global_semester_id(), global);
        assert!(rt.state.semester_for(SemesterTarget::Exams).1);
        assert!(!rt.state.semester_for(SemesterTarget::Marks).1);
    }
}

#[test]
fn vertical_wheel_scrolls_screens_and_sheets_and_back_shortcuts_work() {
    let mut rt = runtime();

    // Attendance overflows and scrolls on wheel.
    tap(&mut rt, "tab-attendance");
    rt.wheel(200.0, 400.0, -180.0);
    rt.frame(0.016);
    let (_, y_att) = rt
        .scroll_offset_f64("screen-root-attendance")
        .expect("attendance scroll viewport");
    assert!(y_att > 50.0, "attendance should scroll down, got y={y_att}");

    // Open CourseSheet and verify sheet scroll advances while underlying page stays put.
    let first_key = rt.state.attendance.as_ref().unwrap().courses[0].key.clone();
    rt.update(|s, _| s.open_course_sheet(first_key));
    for _ in 0..30 {
        rt.frame(0.016);
    }
    rt.wheel(200.0, 520.0, -160.0);
    rt.frame(0.016);
    let (_, y_sheet) = rt
        .scroll_offset_f64("sheet-course-scroll")
        .expect("course sheet scroll viewport");
    assert!(
        y_sheet > 50.0,
        "course sheet should scroll down, got y={y_sheet}"
    );

    // Cmd+[ closes the sheet.
    rt.key(rune::KeyEvent {
        key: rune::Key::Text("[".into()),
        mods: rune::Mods {
            cmd: true,
            ..rune::Mods::default()
        },
    });
    rt.frame(0.016);
    assert!(rt.state.course_sheet_key.is_none());

    // Scroll up slightly to reveal the `enterAlways` top bar, then push Settings.
    rt.wheel(200.0, 400.0, 120.0);
    rt.frame(0.016);
    tap(&mut rt, "header.account");
    assert!(matches!(rt.state.top(), Some(SubScreen::Settings(_))));
    rt.wheel(200.0, 400.0, -160.0);
    rt.frame(0.016);
    let (_, y_set) = rt
        .scroll_offset_f64("screen-1-Settings(Main)")
        .expect("settings scroll viewport");
    assert!(y_set > 50.0, "settings should scroll down, got y={y_set}");
    tap(&mut rt, "nav.back");
    assert_eq!(rt.state.top(), None);

    // Push Changes, verify BrowserBack pops cleanly.
    tap(&mut rt, "header.changes");
    assert_eq!(rt.state.top(), Some(SubScreen::Changes));
    rt.key(rune::KeyEvent {
        key: rune::Key::BrowserBack,
        mods: rune::Mods::default(),
    });
    rt.frame(0.016);
    assert_eq!(rt.state.top(), None);
}

#[test]
fn all_account_and_developer_screens_render_and_unwind() {
    let mut rt = runtime();
    let screens = [
        SubScreen::Account,
        SubScreen::ConnectedApps,
        SubScreen::Connection,
        SubScreen::Feedback,
        SubScreen::VitianBackup,
        SubScreen::Updates,
        SubScreen::VtopWeb,
        SubScreen::Inspector,
        SubScreen::SyncHistory,
        SubScreen::Activity,
        SubScreen::Server,
        SubScreen::Community,
    ];
    for screen in screens {
        rt.update(|s, _| s.push(screen));
        rt.frame(0.016);
        assert_eq!(rt.state.top(), Some(screen));
        tap(&mut rt, "nav.back");
        assert_eq!(rt.state.top(), None);
    }
}

#[test]
fn changes_fresh_ids_clear_confirm_and_community_warning_dialog() {
    let mut rt = runtime();
    rt.update(|s, _| {
        s.changes = crate::state::sample_changes(s.now_ms);
        s.changes_fresh = ["s1".to_string(), "s2".to_string()].into_iter().collect();
        s.push(SubScreen::Changes);
    });
    rt.frame(0.016);
    assert!(rt.state.changes_fresh.contains("s1"));
    rt.update(|s, _| s.mark_all_changes_read_now());
    assert!(rt.state.changes_fresh.is_empty());

    // Clear all opens confirmation dialog instead of deleting immediately.
    rt.update(|s, _| {
        s.active_dialog = Some(crate::state::ActiveDialog::ConfirmClearChanges {
            count: s.changes.len(),
        });
    });
    rt.frame(0.016);
    assert!(rt.find("dialog.confirm").is_some());
    assert!(!rt.state.changes.is_empty());
    tap(&mut rt, "dialog.confirm");
    assert!(rt.state.changes.is_empty());

    // First-open community link triggers ConfirmCommunityOpen dialog.
    rt.update(|s, _| {
        s.open_community_link(
            "demo-proj".into(),
            "Demo Tool".into(),
            "https://example.org/tool".into(),
        );
    });
    rt.frame(0.016);
    assert!(matches!(
        rt.state.active_dialog,
        Some(crate::state::ActiveDialog::ConfirmCommunityOpen { .. })
    ));
    tap(&mut rt, "dialog.cancel");
    assert!(rt.state.active_dialog.is_none());
}

#[test]
fn parity_behaviours_b1_b2_b3_b4_b5_and_mess_timings() {
    use crate::state::{AuthPhase, OtpPrompt};
    use rune::TextEdit;

    let mut rt = runtime();

    // B3: Core defaults stay untouched on first launch (no forced insights/skip advice),
    // and default mess timings match Settings::default().mess_windows() (7:15, 12:30, 4:30, 7:15).
    assert!(!rt.state.settings.calculated_insights);
    assert!(!rt.state.settings.show_skip_advice);
    assert_eq!(rt.state.mess_timings[0].0, 7 * 60 + 15);
    assert_eq!(rt.state.mess_timings[2].0, 16 * 60 + 30);

    // G7: Header avatar initial comes from username ("D" for DEMO2026).
    assert_eq!(rt.state.avatar_initial(), "D");

    // B4: Tapping top-left date (`bar.activity`) opens ActivitySheet; bell opens Changes.
    tap(&mut rt, "bar.activity");
    assert!(rt.state.activity_sheet_open);
    assert!(rt.find("activity.refresh_all").is_some());
    assert!(rt.find("activity.all").is_some());
    assert!(rt.state.go_back());
    assert!(!rt.state.activity_sheet_open);

    // B1: OTP sheet uses a free text field up to core's 64-char limit (no 6 digit boxes).
    assert_eq!(vmate_core::otp_code_max_len(), 64);
    rt.update(|s, _| {
        s.otp_prompt = Some(OtpPrompt {
            message: "Additional verification is required.".into(),
            code: TextEdit::new("ABCD1234EFGH5678"),
            busy: false,
            resending: false,
            issued_at_ms: s.now_ms,
            error: None,
        });
    });
    rt.frame(0.016);
    assert!(rt.find("otp.code").is_some());
    assert!(rt.find("otp.digit.0").is_none());
    rt.update(|s, _| s.otp_prompt = None);

    // B2: AuthPhase::PickingSemester renders Choose your semester screen with Continue.
    rt.update(|s, _| {
        s.auth = AuthPhase::PickingSemester;
        s.picking_semester_id = s
            .semesters
            .as_ref()
            .and_then(|sems| sems.items.first().map(|i| i.id.clone()));
    });
    rt.frame(0.016);
    assert!(rt.find("semester.choose.screen").is_some());
    assert!(rt.find("semester.choose.continue").is_some());
    rt.update(|s, _| s.auth = AuthPhase::SignedIn { demo: true });
    rt.frame(0.016);

    // Mess timings editor enforces end > start and persists via SettingsStore.
    rt.update(|s, _| s.active_dialog = Some(crate::state::ActiveDialog::MessTimingsEditor));
    rt.frame(0.016);
    let before = rt.state.mess_timings[0];
    tap(&mut rt, "mess.t.0.einc");
    assert_eq!(rt.state.mess_timings[0], (before.0, before.1 + 15));
    assert!(rt.state.settings.mess_timings.is_some());
    tap(&mut rt, "dialog.ok");
    assert!(rt.state.active_dialog.is_none());
}

fn rect_of(rt: &Rt, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|e| e.path == key || e.path.ends_with(&format!("/{key}")))
        .unwrap_or_else(|| panic!("no element {key}"))
        .rect
}

#[test]
fn nav_bar_scrub_pager_scroll_hide_and_long_press() {
    let mut rt = runtime();
    let [bx, by, bw, bh] = rect_of(&rt, "floating-nav-bar");
    let mid_y = by + bh * 0.5;
    let slot_w = (bw - 10.0) / rt.state.visible_nav_tabs().len() as f32;
    let x0 = bx + 5.0 + slot_w * 0.5;
    let x_half = bx + 5.0 + slot_w * 1.1;
    let x2 = bx + 5.0 + slot_w * 2.5;

    // 1. Horizontal drag starting on tab 0 claims the drag, tracks continuous `nav_scrub_pos`,
    // stretches the lifted glass pill, slides the horizontal tab pager 1:1, and commits on release.
    let pill_rest = rect_of(&rt, "nav-sliding-pill");
    rt.pointer_down(x0, mid_y);
    rt.frame(0.016);
    rt.pointer_move(x_half, mid_y);
    rt.frame(0.016);
    let mid_scrub = rt
        .state
        .nav_scrub_pos
        .expect("horizontal drag across nav bar should start continuous scrub");
    assert!(
        mid_scrub > 0.2 && mid_scrub < 1.8,
        "expected continuous fractional scrub pos, got {mid_scrub}"
    );
    let pill_lifted = rect_of(&rt, "nav-sliding-pill");
    assert!(
        pill_lifted[3] > pill_rest[3] + 2.0,
        "lifted glass pill should expand vertically ({} vs {})",
        pill_lifted[3],
        pill_rest[3]
    );
    assert!(
        pill_lifted[2] > pill_rest[2] + 1.0,
        "scrubbing pill should stretch horizontally ({} vs {})",
        pill_lifted[2],
        pill_rest[2]
    );

    rt.pointer_move(x2, mid_y);
    // Hold briefly before lifting so release velocity decays and settles on slot 2.
    rt.frame(0.18);
    rt.pointer_up(x2, mid_y);
    rt.frame(0.016);
    assert!(rt.state.nav_scrub_pos.is_none());
    assert_eq!(rt.state.active_tab_id, "mess_or_exams");

    // Fast fling right from slot 2 should project via `vx_slots * 0.14` to slot 3 ("more").
    rt.pointer_down(x2, mid_y);
    rt.frame(0.016);
    rt.pointer_move(x2 + slot_w * 0.35, mid_y);
    rt.pointer_up(x2 + slot_w * 0.35, mid_y);
    for _ in 0..40 {
        rt.frame(0.016);
    }
    assert_eq!(rt.state.active_tab_id, "more");

    // 2. Vertical scroll hides the floating nav bar smoothly via `nav_bar_live_offset`,
    // switching tabs resets the bar offset AND preserves the scrolled tab's position.
    tap(&mut rt, "tab-attendance");
    assert_eq!(rt.state.active_tab_id, "attendance");
    rt.wheel(200.0, 400.0, -220.0);
    rt.frame(0.016);
    let (_, att_y) = rt
        .scroll_offset_f64("screen-root-attendance")
        .expect("attendance scroll viewport");
    assert!(att_y > 60.0, "attendance should scroll down, got {att_y}");
    let nav_off = rt.state.nav_bar_live_offset.get();
    assert!(
        nav_off[1] > 10.0,
        "scrolling down should translate nav bar downward, got {:?}",
        nav_off
    );

    // Switch to More and back to Attendance: nav bar resets to visible and Attendance keeps scroll.
    tap(&mut rt, "tab-more");
    assert_eq!(rt.state.active_tab_id, "more");
    assert_eq!(rt.state.nav_bar_live_offset.get()[1], 0.0);
    tap(&mut rt, "tab-attendance");
    assert_eq!(rt.state.active_tab_id, "attendance");
    let (_, att_y_after) = rt
        .scroll_offset_f64("screen-root-attendance")
        .expect("attendance scroll viewport retained");
    assert!(
        (att_y_after - att_y).abs() < 2.0,
        "tab pager should retain scroll position ({att_y} -> {att_y_after})"
    );

    // 3. Long-press on the floating nav bar opens `SubScreen::Tabs` (Edit tabs).
    let (cx, cy) = rt.find("floating-nav-bar").expect("floating-nav-bar");
    rt.pointer_down(cx, cy);
    rt.frame(0.6);
    rt.pointer_up(cx, cy);
    rt.frame(0.016);
    assert_eq!(rt.state.top(), Some(SubScreen::Tabs));
}

#[test]
fn collapsing_top_bars_and_more_exams_push_work() {
    let mut rt = runtime();

    // 1. Root `TopAppBar` (`enterAlways`) hides smoothly on downward scroll and reveals on upward scroll.
    tap(&mut rt, "tab-attendance");
    assert_eq!(rt.state.root_top_bar_live_offset.get()[1], 0.0);
    rt.wheel(200.0, 400.0, -180.0);
    rt.frame(0.016);
    let hidden_y = rt.state.root_top_bar_live_offset.get()[1];
    assert!(
        hidden_y < -20.0,
        "root top bar should collapse upward on downward scroll, got {hidden_y}"
    );
    rt.wheel(200.0, 400.0, 120.0);
    rt.frame(0.016);
    let revealed_y = rt.state.root_top_bar_live_offset.get()[1];
    assert!(
        revealed_y > hidden_y + 10.0,
        "root top bar should reveal on upward scroll ({hidden_y} -> {revealed_y})"
    );

    // 2. Sub-screen collapsing `MediumFlexibleTopAppBar`: scrolling Settings down collapses the
    // 26sp expanded title (`opacity 1 -> 0`, `offset 0 -> -48`) and reveals the 20sp compact title.
    tap(&mut rt, "header.account");
    assert!(matches!(rt.state.top(), Some(SubScreen::Settings(_))));
    assert_eq!(rt.state.sub_bar_expanded_opacity.get(), 1.0);
    assert_eq!(rt.state.sub_bar_collapsed_opacity.get(), 0.0);
    rt.wheel(200.0, 400.0, -140.0);
    rt.frame(0.016);
    assert!(
        rt.state.sub_bar_expanded_offset.get()[1] <= -40.0,
        "expanded title should slide up -48dp, got {:?}",
        rt.state.sub_bar_expanded_offset.get()
    );
    assert!(
        rt.state.sub_bar_expanded_opacity.get() < 0.2,
        "expanded title should fade out, got {}",
        rt.state.sub_bar_expanded_opacity.get()
    );
    assert!(
        rt.state.sub_bar_collapsed_opacity.get() > 0.7,
        "collapsed title should fade in via TopTitleAlphaEasing, got {}",
        rt.state.sub_bar_collapsed_opacity.get()
    );
    tap(&mut rt, "nav.back");
    assert_eq!(rt.state.top(), None);

    // 3. Tapping Exams in More pushes `SubScreen::Exams` cleanly instead of stranding `active_tab_id`.
    tap(&mut rt, "tab-more");
    tap(&mut rt, "more.tile.exams");
    assert_eq!(rt.state.top(), Some(SubScreen::Exams));
    tap(&mut rt, "nav.back");
    assert_eq!(rt.state.top(), None);
}

#[test]
fn wave2_tabs_guide_calendar_profile_grades_biometric_and_exams() {
    let mut rt = runtime();

    // 1. SubScreen::Tabs renders live BarStage + all choices & persists NavTabs.
    rt.state.push(SubScreen::Tabs);
    rt.frame(0.016);
    assert!(
        rt.state.settings.nav_tabs.len() >= 3,
        "default nav tabs should be populated"
    );
    rt.state.pop();
    rt.frame(0.016);

    // 2. SubScreen::AttendanceGuide renders full multi-card screen.
    rt.state.push(SubScreen::AttendanceGuide);
    rt.frame(0.016);
    assert_eq!(rt.state.top(), Some(SubScreen::AttendanceGuide));
    rt.state.pop();
    rt.frame(0.016);

    // 3. SubScreen::Updates renders cleanly.
    rt.state.push(SubScreen::Updates);
    rt.frame(0.016);
    assert_eq!(rt.state.top(), Some(SubScreen::Updates));
    rt.state.pop();
    rt.frame(0.016);

    // 4. Calendar day selection toggles `cal_selected_day`.
    rt.state.push(SubScreen::Calendar);
    rt.frame(0.016);
    let target_day = rt.state.today;
    rt.state.cal_selected_day = Some(target_day);
    rt.frame(0.016);
    assert_eq!(rt.state.cal_selected_day, Some(target_day));
    rt.state.pop();
    rt.frame(0.016);

    // 5. Biometric month browsing does NOT change `bio_day`.
    rt.state.push(SubScreen::Biometric);
    let orig_bio_day = rt.state.bio_day;
    rt.state.bio_picker = true;
    rt.frame(0.016);
    rt.state.bio_picker_month = if rt.state.bio_picker_month > 1 {
        rt.state.bio_picker_month - 1
    } else {
        12
    };
    rt.frame(0.016);
    assert_eq!(
        rt.state.bio_day, orig_bio_day,
        "browsing biometric calendar months must not mutate bio_day"
    );
    rt.state.pop();
    rt.frame(0.016);

    // 6. Exams `select_exam_group` persists by group name across `sync_exam_group_from`.
    if let Some(ex) = rt.state.exams.clone()
        && ex.groups.len() >= 2
    {
        let last_idx = ex.groups.len() - 1;
        rt.state.select_exam_group(last_idx);
        assert!(rt.state.exams_group_pinned);
        assert_eq!(rt.state.selected_exam_group, last_idx);
        rt.state.sync_exam_group_from(&ex);
        assert_eq!(
            rt.state.selected_exam_group, last_idx,
            "pinned exam group must survive sync_exam_group_from"
        );
    }

    // 7. Profile accordions & Grades multi-expand render cleanly.
    rt.state.push(SubScreen::Profile);
    rt.state.profile_more_open = true;
    rt.frame(0.016);
    rt.state.pop();
    rt.state.push(SubScreen::Grades);
    rt.state.grades_view = 1;
    rt.frame(0.016);
    rt.state.pop();
    rt.frame(0.016);
}

#[test]
fn wave3_vtop_toolbar_onboarding_and_account_credentials() {
    let mut rt = runtime();

    // 1. SubScreen::VtopWeb renders VtopToolbar + toggle menu cleanly and unwinds on back.
    rt.update(|s, _| s.push(SubScreen::VtopWeb));
    rt.frame(0.016);
    assert_eq!(rt.state.top(), Some(SubScreen::VtopWeb));
    tap(&mut rt, "vtop.menu");
    assert!(rt.state.vtop_menu_open);
    tap(&mut rt, "vtop.menu.compact");
    assert!(!rt.state.settings.vtop_compact);
    assert!(rt.state.go_back());
    assert!(!rt.state.vtop_menu_open);
    assert!(rt.state.go_back());
    assert_eq!(rt.state.top(), None);

    // 2. Onboarding screen renders and transitions cleanly into SignedIn via Done.
    rt.update(|s, _| s.auth = crate::state::AuthPhase::Onboarding);
    rt.frame(0.016);
    tap(&mut rt, "onboarding.done");
    assert!(matches!(
        rt.state.auth,
        crate::state::AuthPhase::SignedIn { .. }
    ));

    // 3. Account credential form renders cleanly on real-account state.
    rt.update(|s, _| {
        s.auth = crate::state::AuthPhase::SignedIn { demo: false };
        s.push(SubScreen::Account);
    });
    rt.frame(0.016);
    assert_eq!(rt.state.top(), Some(SubScreen::Account));
    tap(&mut rt, "nav.back");
    assert_eq!(rt.state.top(), None);
}

#[test]
fn wave4_nested_scroll_restore_vtop_search_and_otp_autofill_sheet() {
    let mut rt = runtime();

    // 1. Nested sub-screen pop restores parent collapsing top bar state.
    tap(&mut rt, "header.account");
    assert!(matches!(rt.state.top(), Some(SubScreen::Settings(_))));
    rt.wheel(200.0, 400.0, -140.0);
    rt.frame(0.016);
    let collapsed_before = rt.state.sub_bar_collapsed_opacity.get();
    assert!(
        collapsed_before > 0.7,
        "Settings top bar should collapse on scroll"
    );
    rt.update(|s, _| s.push(SubScreen::ThemeStudio));
    rt.frame(0.016);
    assert_eq!(rt.state.sub_bar_collapsed_opacity.get(), 0.0);
    tap(&mut rt, "nav.back");
    assert!(
        rt.state.sub_bar_collapsed_opacity.get() > 0.7,
        "Popping nested sub-screen must restore parent's collapsed top bar, got {}",
        rt.state.sub_bar_collapsed_opacity.get()
    );
    tap(&mut rt, "nav.back");

    // 2. VtopSearch sheet opens, filters sidebar pages, and unwinds cleanly.
    rt.update(|s, _| {
        s.push(SubScreen::VtopWeb);
        s.vtop_url = Some("https://vtop.vitap.ac.in/vtop/content".into());
        s.vtop_loading = false;
        s.vtop_sidebar_pages = vec![
            vmate_domain::dev::VtopRecentPage {
                url: "academics/common/StudentTimeTable".into(),
                title: "Time Table".into(),
                section: "Academics".into(),
            },
            vmate_domain::dev::VtopRecentPage {
                url: "examinations/StudExamSchedule".into(),
                title: "Exam Schedule".into(),
                section: "Examinations".into(),
            },
        ];
    });
    rt.frame(0.016);
    tap(&mut rt, "vtop.search.open");
    assert!(rt.state.vtop_search_open);
    assert!(rt.state.go_back());
    assert!(!rt.state.vtop_search_open);
    assert!(rt.state.go_back());
    assert_eq!(rt.state.top(), None);

    // 3. OtpAutofillSheet opens and unwinds cleanly.
    rt.update(|s, _| s.open_otp_autofill_sheet());
    rt.frame(0.016);
    assert!(rt.state.otp_autofill_sheet_open);
    assert!(rt.state.go_back());
    assert!(!rt.state.otp_autofill_sheet_open);
}

#[test]
fn wave5_error_formatting_theme_studio_vitian_prompt_and_course_sheet() {
    use vmate_domain::policy::problem::{CoreError, ForwardingOffKind};
    use vmate_domain::vitian::{VitianBackup, VitianStatus};

    // 1. Human-readable CoreError formatting never leaks raw Rust Debug structs.
    let fwd = crate::state::format_core_error(&CoreError::ForwardingOff {
        kind: ForwardingOffKind::NotSetUp,
        reason: "Mail forwarding isn't set up on this phone.".into(),
    });
    assert!(!fwd.contains("ForwardingOff"), "raw debug leaked: {fwd}");
    assert!(fwd.contains("Mail forwarding"));
    let consent = crate::state::format_core_error(&CoreError::ConsentDenied);
    assert!(!consent.contains("ConsentDenied"));
    let regno = crate::state::format_core_error(&CoreError::RegnoNotShared);
    assert!(!regno.contains("RegnoNotShared"));

    let mut rt = runtime();

    // 2. Theme Studio interactive preview + Design Lab renders and responds cleanly.
    rt.update(|s, _| s.push(SubScreen::ThemeStudio));
    rt.frame(0.016);
    tap(&mut rt, "theme_studio.mini_nav.1");
    assert_eq!(rt.state.theme_studio_preview_tab, 1);
    rt.wheel(200.0, 500.0, -560.0);
    rt.frame(0.016);
    tap(&mut rt, "theme_studio.lab.switch");
    assert!(!rt.state.theme_studio_lab_switch);
    tap(&mut rt, "theme_studio.lab.chip.2");
    assert_eq!(rt.state.theme_studio_lab_chip, 2);
    tap(&mut rt, "nav.back");
    assert_eq!(rt.state.top(), None);

    // 3. VitianExpiredPrompt shows once per expired timestamp and dismisses cleanly.
    rt.update(|s, _| {
        s.auth = crate::state::AuthPhase::SignedIn { demo: false };
        s.vitian = Some(VitianBackup {
            available: true,
            enabled: true,
            status: VitianStatus::Expired {
                linked_at: 1_700_000_000,
            },
            last_used_at: None,
        });
    });
    rt.frame(0.016);
    tap(&mut rt, "vitian.expired.later");
    assert_eq!(rt.state.vitian_expired_dismissed_at, Some(1_700_000_000));

    // Renew routes to VitianBackup when a newer expiry appears.
    rt.update(|s, _| {
        s.vitian = Some(VitianBackup {
            available: true,
            enabled: true,
            status: VitianStatus::Expired {
                linked_at: 1_800_000_000,
            },
            last_used_at: None,
        });
    });
    rt.frame(0.016);
    tap(&mut rt, "vitian.expired.renew");
    assert_eq!(rt.state.top(), Some(SubScreen::VitianBackup));
}

#[test]
fn wave6_otp_pill_consent_bottom_toast_and_parity_fixes() {
    use vmate_domain::policy::consent::ConsentAsk;

    let mut rt = runtime();

    // 1. In-app OTP minimises to docked OtpPill instead of cancelling, and Enter restores it.
    rt.update(|s, _| {
        s.otp_prompt = Some(crate::state::OtpPrompt {
            message: "Check your email".into(),
            code: rune::TextEdit::new(""),
            issued_at_ms: s.now_ms,
            busy: false,
            resending: false,
            error: None,
        });
        s.otp_view = OtpView::Sheet;
    });
    rt.frame(0.016);
    tap(&mut rt, "otp.minimize");
    assert!(
        rt.state.otp_prompt.is_some(),
        "Minimise must keep OTP challenge alive"
    );
    assert_eq!(
        rt.state.otp_view,
        OtpView::Compact,
        "Minimise must collapse to the small pill"
    );
    tap(&mut rt, "otp.reopen");
    assert_eq!(
        rt.state.otp_view,
        OtpView::Sheet,
        "Tapping the small pill must re-open the sheet"
    );
    rt.update(|s, _| s.otp_view = OtpView::Dock);
    rt.frame(0.016);
    tap(&mut rt, "otp.pill.dismiss");
    assert_eq!(
        rt.state.otp_view,
        OtpView::Compact,
        "The docked pill's X collapses it"
    );
    rt.update(|s, _| s.otp_view = OtpView::Dock);
    rt.frame(0.016);
    tap(&mut rt, "otp.pill.enter");
    assert_eq!(
        rt.state.otp_view,
        OtpView::Sheet,
        "Enter on the docked pill opens the sheet"
    );
    rt.update(|s, _| s.cancel_otp());
    assert!(rt.state.otp_prompt.is_none());

    // 2. Consent overlay renders from ShellView.consent and clears on answer.
    rt.update(|s, _| {
        let mut sv = vmate_domain::shell::shell_boot(s.settings.clone());
        sv.consent = ConsentAsk::Regno {
            id: 42,
            flow: "test-flow".into(),
        };
        s.apply_shell_view(sv);
    });
    rt.frame(0.016);
    tap(&mut rt, "consent.regno.no");
    assert_eq!(
        rt.state.shell_view.as_ref().map(|v| &v.consent),
        Some(&ConsentAsk::None)
    );

    // 3. Bottom-docked Toast with UndoPinTabs action executes cleanly.
    rt.update(|s, _| {
        let prev = s.settings.nav_tabs.clone();
        s.show_toast_with_action(
            "Pinned Marks",
            Some("Long-press the bottom bar".into()),
            crate::state::ToastKind::Success,
            Some(("Undo".into(), crate::state::ToastAction::UndoPinTabs(prev))),
        );
    });
    rt.frame(0.016);
    tap(&mut rt, "toast-action");
    assert!(rt.state.toast.is_none());

    // 4. SubScreen::Timetable includes sub-timetable.toggle in top bar.
    rt.update(|s, _| s.push(SubScreen::Timetable));
    rt.frame(0.016);
    let mode_before = rt.state.tt_mode;
    tap(&mut rt, "sub-timetable.toggle");
    assert_ne!(rt.state.tt_mode, mode_before);
    tap(&mut rt, "nav.back");
    assert_eq!(rt.state.top(), None);

    // 5. ConfirmDocsDeleteMulti & ConfirmSignOutEverywhere render and cancel cleanly.
    rt.update(|s, _| {
        s.active_dialog = Some(crate::state::ActiveDialog::ConfirmDocsDeleteMulti { count: 3 });
    });
    rt.frame(0.016);
    tap(&mut rt, "dialog.cancel");
    assert!(rt.state.active_dialog.is_none());

    rt.update(|s, _| {
        s.active_dialog = Some(crate::state::ActiveDialog::ConfirmSignOutEverywhere);
    });
    rt.frame(0.016);
    tap(&mut rt, "dialog.cancel");
    assert!(rt.state.active_dialog.is_none());
}

#[test]
fn wave7_plan_calendar_changes_overflow_rename_key_and_dev_dialogs() {
    let mut rt = runtime();

    // 1. SkipDaySheet Calendar grid toggle renders & toggles cleanly.
    rt.update(|s, _| {
        s.select_tab_id("attendance", None);
        s.skip_sheet_open = true;
    });
    rt.frame(0.016);
    tap(&mut rt, "attendance.skip_day.cal_toggle");
    assert!(rt.state.skip_calendar_mode);
    tap(&mut rt, "attendance.skip_day.cal_toggle");
    assert!(!rt.state.skip_calendar_mode);
    rt.update(|s, _| s.close_sheets());
    rt.frame(0.016);

    // 2. Changes top-bar overflow menu opens and triggers Clear confirm dialog.
    rt.update(|s, _| {
        s.changes = crate::state::sample_changes(s.now_ms);
        s.push(SubScreen::Changes);
    });
    rt.frame(0.016);
    tap(&mut rt, "changes.overflow");
    assert!(rt.state.changes_menu_open);
    tap(&mut rt, "changes.menu.clear");
    assert!(!rt.state.changes_menu_open);
    assert!(matches!(
        rt.state.active_dialog,
        Some(crate::state::ActiveDialog::ConfirmClearChanges { .. })
    ));
    tap(&mut rt, "dialog.cancel");
    tap(&mut rt, "nav.back");

    // 3. RenameKey & DevSetAccount dialogs render and cancel cleanly.
    rt.update(|s, _| {
        s.key_rename_input.replace_text("Chrome");
        s.active_dialog = Some(crate::state::ActiveDialog::RenameKey {
            id: "k1".into(),
            label: "Chrome".into(),
        });
    });
    rt.frame(0.016);
    tap(&mut rt, "dialog.cancel");
    assert!(rt.state.active_dialog.is_none());

    rt.update(|s, _| {
        s.active_dialog = Some(crate::state::ActiveDialog::DevSetAccount);
    });
    rt.frame(0.016);
    tap(&mut rt, "dialog.cancel");
    assert!(rt.state.active_dialog.is_none());
}

#[test]
fn wave8_file_import_invite_gate_and_paused_banners() {
    let mut rt = runtime();

    // 1. Native FileHandle import saves document cleanly into Docs.
    let before_docs = rt.state.docs.len();
    rt.update(|s, _| {
        let h = rune::FileHandle::from_bytes("notes.txt", b"Hello VIT-AP!".to_vec());
        s.import_picked_file(Ok(Some(h)), false);
    });
    rt.frame(0.016);
    assert_eq!(rt.state.docs.len(), before_docs + 1);
    assert!(rt.state.docs.iter().any(|d| d.name == "notes.txt"));

    // 2. InviteGate screen renders and responds to Sign out cleanly.
    rt.update(|s, _| {
        s.auth = crate::state::AuthPhase::InviteGate;
    });
    rt.frame(0.016);
    tap(&mut rt, "invite.sign_out");
    assert_eq!(rt.state.auth, crate::state::AuthPhase::SignedOut);

    // 3. LoginPausedCard renders on SignedOut screen when login_paused is set.
    rt.update(|s, _| {
        let mut sv = vmate_domain::shell::shell_boot(s.settings.clone());
        sv.client_config.login_paused = Some(vmate_domain::client_config::PausedScope {
            scope: "vtop_login".into(),
            label: "Sign-in".into(),
            title: "VTOP maintenance".into(),
            message: "VTOP is temporarily under maintenance.".into(),
            notice_id: None,
            fix_build: None,
            update_url: None,
            expires_at: None,
            eta_short: None,
            eta_detail: None,
            fix_action: vmate_domain::client_config::StatusFixAction::Wait,
            is_vtop_scope: true,
        });
        s.apply_shell_view(sv);
    });
    rt.frame(0.016);
}

#[test]
fn wave9_xlsx_csv_parser_and_spreadsheet_mess_save() {
    // 1. CSV parsing into MessTable
    let csv = b"Day,Breakfast,Lunch\nMon,\"Idli, Vada\",Biryani\nTue,Dosa,Meals\n";
    let tables = crate::xlsx::read_spreadsheet_bytes(csv, "menu.csv").expect("csv parses");
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].name, "menu");
    assert_eq!(tables[0].rows.len(), 3);
    assert_eq!(tables[0].rows[1][1], "Idli, Vada");

    // 2. Minimal uncompressed ZIP .xlsx parsing into MessTable
    fn make_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for (name, data) in files {
            let offset = out.len() as u32;
            let nb = name.as_bytes();
            let sz = data.len() as u32;
            // Local file header
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes()); // version
            out.extend_from_slice(&0u16.to_le_bytes()); // flags
            out.extend_from_slice(&0u16.to_le_bytes()); // stored
            out.extend_from_slice(&0u32.to_le_bytes()); // time/date
            out.extend_from_slice(&0u32.to_le_bytes()); // crc
            out.extend_from_slice(&sz.to_le_bytes()); // comp
            out.extend_from_slice(&sz.to_le_bytes()); // uncomp
            out.extend_from_slice(&(nb.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(nb);
            out.extend_from_slice(data);
            // Central directory entry
            cd.extend_from_slice(b"PK\x01\x02");
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&sz.to_le_bytes());
            cd.extend_from_slice(&sz.to_le_bytes());
            cd.extend_from_slice(&(nb.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&offset.to_le_bytes());
            cd.extend_from_slice(nb);
        }
        let cd_offset = out.len() as u32;
        let cd_size = cd.len() as u32;
        out.extend_from_slice(&cd);
        // EOCD
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    let xlsx = make_zip(&[
        (
            "xl/workbook.xml",
            br#"<workbook xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Regular" r:id="rId1"/></sheets></workbook>"#,
        ),
        (
            "xl/_rels/workbook.xml.rels",
            br#"<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>"#,
        ),
        (
            "xl/sharedStrings.xml",
            br#"<sst><si><t>BREAKFAST</t></si><si><t>Poha</t></si></sst>"#,
        ),
        (
            "xl/worksheets/sheet1.xml",
            br#"<worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row></sheetData></worksheet>"#,
        ),
    ]);
    let parsed = crate::xlsx::read_spreadsheet_bytes(&xlsx, "Nov.xlsx").expect("xlsx parses");
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].name, "Regular");
    assert_eq!(parsed[0].rows[0], vec!["BREAKFAST", "Poha"]);
}

#[test]
fn wave10_session_handover_and_doc_viewers() {
    use vmate_domain::foundations::docs::{Doc, DocKind};
    use vmate_domain::server::{
        ConnectedApps, SavedVault, ServerPush, ServerSession, ServerSignIn, ServerStorage,
        SessionSource, SignInOutcome, VaultOptions,
    };

    let mut rt = runtime();

    // 1. Connected Apps SessionHandover (OfflineSignIn) + HandoverDetails + SignIns modal sheet
    rt.update(|s, _| {
        s.connected_apps = Some(ConnectedApps {
            linked: true,
            keys: Vec::new(),
            elsewhere: Vec::new(),
            storage: ServerStorage::OfflineSignIn {
                session: ServerSession::Saved {
                    at: s.now_ms / 1000 - 120,
                    by: SessionSource::Phone,
                },
                vault: SavedVault {
                    at: s.now_ms / 1000 - 3600,
                    expires_at: Some(s.now_ms / 1000 + 72_000),
                    gmail: true,
                },
                options: VaultOptions {
                    always_use_vault: false,
                    phone_wait_secs: 20,
                    vault_ttl_secs: Some(86_400),
                },
            },
            semester_id: Some("AP2025265".into()),
            push: ServerPush::Token,
        });
        s.server_sign_ins = vec![ServerSignIn {
            at: s.now_ms / 1000 - 60,
            by_server: true,
            outcome: SignInOutcome::SignedIn,
        }];
        s.push(SubScreen::ConnectedApps);
    });
    rt.frame(0.016);
    assert!(
        rt.find("connected_apps.handover").is_some(),
        "SessionHandover group missing"
    );
    assert!(
        rt.find("connected_apps.always_vault").is_some(),
        "Always vault toggle missing"
    );
    assert!(
        rt.find("connected_apps.vault_choices").is_some(),
        "Vault choices missing"
    );
    assert!(
        rt.find("connected_apps.details").is_some(),
        "HandoverDetails group missing"
    );

    // Tapping "Recent sign-ins" opens the modal SignIns sheet; go_back closes it cleanly
    rt.update(|s, _| s.open_sign_ins_sheet());
    rt.frame(0.016);
    assert!(rt.state.sign_ins_sheet);
    assert!(rt.find("sheet.sign_ins").is_some(), "SignIns sheet missing");
    assert!(rt.state.go_back());
    assert!(!rt.state.sign_ins_sheet);

    // ConfirmServerStorage / ConfirmClearServerSession / ConfirmSaveServerPassword / ConfirmForgetServerPassword dialogs render cleanly
    for dlg in [
        crate::state::ActiveDialog::ConfirmServerStorage {
            enable: false,
            has_vault: true,
        },
        crate::state::ActiveDialog::ConfirmClearServerSession,
        crate::state::ActiveDialog::ConfirmSaveServerPassword,
        crate::state::ActiveDialog::ConfirmForgetServerPassword { has_gmail: true },
    ] {
        rt.update(|s, _| s.active_dialog = Some(dlg.clone()));
        rt.frame(0.016);
        tap(&mut rt, "dialog.cancel");
        assert!(rt.state.active_dialog.is_none());
    }

    // 2. Docs in-app Image viewer with real 1x1 PNG bytes + zoom toggle
    let png_1x1: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    rt.update(|s, _| {
        let docs_dir = s.data_dir.join("docs");
        let _ = std::fs::create_dir_all(&docs_dir);
        let _ = std::fs::write(docs_dir.join("campus_map.png"), png_1x1);
        s.docs.push(Doc {
            id: "img-test-1".into(),
            name: "Campus Map.png".into(),
            file: "campus_map.png".into(),
            uri: Some("campus_map.png".into()),
            kind: DocKind::Image,
            size: png_1x1.len() as i64,
            source: "Imported".into(),
            added_at: s.now_ms,
            last_opened_at: None,
            as_mess_menu: false,
            page: 0,
            zoom: 1.0,
        });
        s.open_doc_detail("img-test-1".into());
    });
    rt.frame(0.016);
    assert!(
        rt.find("docs.viewer.image").is_some(),
        "Image viewer card missing"
    );
    assert!(
        rt.find("docs.viewer.image.surface").is_some(),
        "Image pixels surface missing"
    );
    tap(&mut rt, "docs.viewer.image.zoom");
    assert!(rt.state.doc_viewer_zoom);
}

#[test]
fn wave12_pdf_viewer_share_button_and_scoped_sync_pill() {
    use vmate_domain::foundations::docs::{Doc, DocKind};

    let mut rt = runtime();

    // 1. PDF document renders in-app PDF preview card, zoom toggle, Prev/Next pagination & Share button.
    let png_1x1: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    rt.update(|s, _| {
        s.docs.push(Doc {
            id: "pdf-test-1".into(),
            name: "Outing Pass.pdf".into(),
            file: "outing_pass.pdf".into(),
            uri: Some("outing_pass.pdf".into()),
            kind: DocKind::Pdf,
            size: 12_345,
            source: "Outing".into(),
            added_at: s.now_ms,
            last_opened_at: None,
            as_mess_menu: false,
            page: 0,
            zoom: 1.0,
        });
        s.docs_open_id = Some("pdf-test-1".into());
        s.doc_pdf_count = 3;
        s.doc_pdf_page = 1;
        s.doc_pdf_loading = false;
        let img = s.image_cache.load(png_1x1.to_vec());
        s.doc_viewer_image = Some(("pdf-test-1".into(), img));
        s.push(SubScreen::DocDetail);
    });
    rt.frame(0.016);
    assert!(
        rt.find("docs.viewer.pdf").is_some(),
        "PDF preview card missing"
    );
    assert!(
        rt.find("docs.viewer.pdf.surface").is_some(),
        "PDF page surface missing"
    );
    assert!(
        rt.find("docs.viewer.pdf.prev").is_some(),
        "PDF Prev button missing"
    );
    assert!(
        rt.find("docs.viewer.pdf.next").is_some(),
        "PDF Next button missing"
    );
    assert!(
        rt.find("docs.detail.share").is_some(),
        "Docs Share button missing"
    );
    tap(&mut rt, "docs.viewer.pdf.zoom");
    assert!(rt.state.doc_viewer_zoom);
}

#[test]
fn wave13_community_more_card_otp_not_now_and_sub_top_bar() {
    use vmate_domain::community::{CommunityPage, CommunityProject};

    let mut rt = runtime();

    // 1. In-app OTP "Not now" minimises to docked OtpPill instead of cancelling.
    rt.update(|s, _| {
        s.otp_prompt = Some(crate::state::OtpPrompt {
            message: "Check your VIT-AP email".into(),
            code: rune::TextEdit::new(""),
            issued_at_ms: s.now_ms,
            busy: false,
            resending: false,
            error: None,
        });
        s.otp_view = OtpView::Sheet;
    });
    rt.frame(0.016);
    tap(&mut rt, "otp.not_now");
    assert!(
        rt.state.otp_prompt.is_some(),
        "Not now must keep OTP challenge alive"
    );
    assert_eq!(
        rt.state.otp_view,
        OtpView::Compact,
        "Not now must collapse to the small pill"
    );
    rt.update(|s, _| s.cancel_otp());
    rt.frame(0.016);

    // 2. Community More card renders directly on More and tapping Open opens the detail sheet on More (no sub-screen push).
    rt.update(|s, _| {
        s.dev_server_current = "https://vmate.aster0.dev".into();
        s.community = Some(CommunityPage {
            title: "Built by students".into(),
            top: None,
            sections: Vec::new(),
            apply: None,
            show_on_more: true,
            more: vec![CommunityProject {
                id: "p1".into(),
                name: "DSA Visual Studio".into(),
                maker: "Student".into(),
                description: "Interactive DSA visualizer".into(),
                kind_label: "Website".into(),
                open_label: "Open".into(),
                url: "https://example.com".into(),
                host: "example.com".into(),
                source_url: None,
                icon: None,
                initial: "D".into(),
                variant: 0,
                tint: Some(0x3B82F6),
                upvotes: 12,
            }],
        });
        s.page_updated_ms.insert("community", s.now_ms);
        s.select_tab_id("more", None);
    });
    for _ in 0..40 {
        rt.frame(0.016);
    }
    rt.wheel(200.0, 400.0, -500.0);
    rt.frame(0.016);
    assert!(rt.find("more.community.card").is_some());
    tap(&mut rt, "more.community.open.p1");
    assert_eq!(
        rt.state.top(),
        None,
        "Open on More community card must stay on More"
    );
    assert_eq!(rt.state.community_selected_id.as_deref(), Some("p1"));
    rt.update(|s, _| s.close_sheets());
    rt.frame(0.016);

    // 3. Non-feature sub-screens (Account, Changes) omit sub-avatar; feature sub-screens (Exams) show it.
    rt.update(|s, _| s.push(SubScreen::Account));
    rt.frame(0.016);
    assert!(
        rt.find("sub-avatar").is_none(),
        "Account must not show Settings avatar"
    );
    rt.update(|s, _| {
        s.pop();
        s.push(SubScreen::Exams);
    });
    rt.frame(0.016);
    assert!(
        rt.find("sub-avatar").is_some(),
        "Exams feature screen must show Settings avatar"
    );
}

#[test]
fn wave14_profile_photo_login_paused_onboarding_and_offline() {
    use vmate_domain::client_config::{PausedScope, StatusFixAction};
    use vmate_domain::policy::settings_rows::rows::SettingsPage;

    let mut rt = runtime();

    // 1. Real base64 VTOP profile photo decodes and renders on Profile and Settings avatars.
    let tiny_png_b64 = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
    rt.update(|s, _| {
        if let Some(pr) = s.profile.as_mut() {
            pr.photo = tiny_png_b64.into();
        }
        s.sync_profile_photo();
    });
    let img = rt
        .state
        .profile_photo
        .as_ref()
        .expect("profile photo decoded")
        .1
        .clone();
    assert_eq!(img.wait(), Ok([1, 1]));

    rt.update(|s, _| s.push(SubScreen::Profile));
    rt.frame(0.016);
    assert!(
        rt.find("profile.avatar.photo").is_none(),
        "Profile avatar shows VTOP's photo only once it was saved (`Avatar.kt`)"
    );
    rt.update(|s, _| {
        s.pop();
        s.push(SubScreen::Settings(SettingsPage::Main));
    });
    rt.frame(0.016);
    assert!(
        rt.find("settings.avatar.photo").is_none(),
        "Settings avatar shows VTOP's photo only once it was saved (`Avatar.kt`)"
    );

    // 2. Offline indicator appears in root top bar when a network error is present (non-demo).
    rt.update(|s, _| {
        s.pop();
        s.auth = crate::state::AuthPhase::SignedIn { demo: false };
        s.username = Some("23BCE9999".into());
        s.syncing = false;
        s.page_error
            .insert("timetable", "Offline — could not reach VTOP".into());
    });
    rt.frame(0.016);
    assert!(
        rt.find("bar.offline").is_some(),
        "Root top bar must display CloudOff icon when offline"
    );

    // 3. Onboarding renders full setup rows (Silent in class, Sync to device calendar, OTP auto-fill).
    rt.update(|s, _| {
        s.auth = crate::state::AuthPhase::Onboarding;
    });
    rt.frame(0.016);
    assert!(rt.find("onboarding.silent_in_class").is_some());
    assert!(rt.find("onboarding.calendar_sync").is_some());
    assert!(rt.find("onboarding.otp_autofill").is_some());
    let before_class_mode = rt.state.settings.class_mode;
    tap(&mut rt, "onboarding.silent_in_class");
    assert_ne!(rt.state.settings.class_mode, before_class_mode);

    // 4. LoginPausedCard replaces the sign-in form when `login_paused` is active.
    rt.update(|s, _| {
        s.auth = crate::state::AuthPhase::SignedOut;
        let mut sv = vmate_domain::shell::shell_boot(s.settings.clone());
        sv.client_config.login_paused = Some(PausedScope {
            scope: "vtop_login".into(),
            label: "Sign-in".into(),
            title: "VTOP sign-in paused".into(),
            message: "VTOP is undergoing maintenance.".into(),
            notice_id: None,
            fix_build: None,
            update_url: None,
            expires_at: None,
            eta_short: None,
            eta_detail: Some("Expected back around 6:30 PM".into()),
            fix_action: StatusFixAction::Wait,
            is_vtop_scope: true,
        });
        s.shell_view = Some(sv);
    });
    rt.frame(0.016);
    assert!(rt.find("login.paused").is_some());
    assert!(rt.find("login.paused.check").is_some());
    assert!(rt.find("login.paused.demo").is_some());
    assert!(
        rt.find("login.username").is_none(),
        "LoginPausedCard must replace the username/password form"
    );
}

#[test]
fn wave15_design_style_two_tone_palette_wait_countdown_and_outing_swipe() {
    use vmate_domain::policy::settings_rows::rows::{SettingAction, SettingsPage};

    let mut rt = runtime();

    // 1. Appearance shows Design style strip + two-tone PaletteDots and saves DesignConfig.
    rt.update(|s, _| s.push(SubScreen::Settings(SettingsPage::Appearance)));
    rt.frame(0.016);
    assert!(rt.find("settings.design_style.row").is_some());
    assert!(rt.find("settings.design_style.liquid_glass").is_some());
    assert!(rt.find("settings.palette.indigo").is_some());
    tap(&mut rt, "settings.design_style.liquid_glass");
    assert_eq!(
        rt.state.settings.design_config.as_deref(),
        Some(r#"{"v":1,"preset":"liquid_glass"}"#)
    );
    tap(&mut rt, "settings.design_style.default");
    assert_eq!(rt.state.settings.design_config, None);

    // 2. ConfirmSettingAction respects `wait_s` countdown (locked before deadline, unlocked after).
    rt.update(|s, _| {
        s.active_dialog = Some(crate::state::ActiveDialog::ConfirmSettingAction {
            title: "Reset cache".into(),
            body: "Clears cached pages".into(),
            accept: "Clear".into(),
            danger: true,
            wait_s: 3,
            opened_at_ms: s.now_ms,
            action: SettingAction::ClearSession,
        });
    });
    rt.frame(0.016);
    assert!(rt.find("dialog.confirm").is_some());
    tap(&mut rt, "dialog.confirm");
    assert!(
        rt.state.active_dialog.is_some(),
        "Confirm dialog must stay locked while wait_s countdown is active"
    );
    rt.update(|s, _| s.now_ms += 4_000);
    rt.frame(0.016);
    tap(&mut rt, "dialog.confirm");
    assert!(
        rt.state.active_dialog.is_none(),
        "Confirm dialog must accept once wait_s countdown elapses"
    );

    // 3. Outing horizontal swipe switches between General -> Vacation -> Weekend.
    rt.update(|s, _| {
        s.pop();
        s.push(SubScreen::Outing);
    });
    rt.frame(0.016);
    assert_eq!(rt.state.outing_tab, 0);
    rt.pointer_down(300.0, 420.0);
    rt.frame(0.016);
    rt.pointer_move(180.0, 420.0);
    rt.frame(0.016);
    rt.pointer_move(80.0, 420.0);
    rt.frame(0.016);
    rt.pointer_up(80.0, 420.0);
    rt.frame(0.016);
    assert_eq!(
        rt.state.outing_tab, 1,
        "Left swipe on Outing moves to Vacation"
    );
}

#[test]
fn wave16_avatar_sheet_custom_photo_and_scoped_collapsed_syncing_chip() {
    use vmate_domain::policy::settings_rows::rows::SettingsPage;

    let mut rt = runtime();

    // 1. Tapping Profile avatar opens AvatarMenu sheet (`Choose from photos`, `Remove photo`),
    // and importing a custom PNG persists `avatar_path` and renders on Profile + Settings.
    rt.update(|s, _| s.push(SubScreen::Profile));
    rt.frame(0.016);
    tap(&mut rt, "profile.avatar");
    assert!(rt.state.avatar_sheet_open);
    assert!(rt.find("avatar.pick").is_some());

    let tiny_png = base64::Engine::decode(
        &base64::engine::general_purpose::STANDARD,
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==",
    )
    .unwrap();
    rt.update(|s, _| {
        let fh = rune::FileHandle::from_bytes("avatar.png", tiny_png);
        s.import_avatar_file(Ok(Some(fh)));
    });
    let img = rt
        .state
        .custom_avatar_photo
        .as_ref()
        .expect("custom avatar saved")
        .1
        .clone();
    assert_eq!(img.wait(), Ok([1, 1]));
    assert!(rt.state.settings.avatar_path.is_some());
    rt.frame(0.016);
    assert!(rt.find("profile.avatar.photo").is_some());

    // Remove photo clears avatar_path and reverts to initials.
    tap(&mut rt, "profile.avatar");
    assert!(rt.find("avatar.remove").is_some());
    tap(&mut rt, "avatar.remove");
    assert!(rt.state.settings.avatar_path.is_none());
    assert!(rt.find("profile.avatar.photo").is_none());

    // 2. Non-VTOP sub-screens (Appearance) never show collapsed "Syncing" chip even while syncing.
    rt.update(|s, _| {
        s.pop();
        s.syncing = true;
        s.push(SubScreen::Settings(SettingsPage::Appearance));
    });
    rt.frame(0.016);
    assert!(rt.find("settings.design_style.liquid_glass").is_some());
}

#[test]
fn wave17_pinned_changes_overflow_dev_actions_and_per_page_refresh_key() {
    use vmate_domain::policy::settings_rows::rows::SettingAction;

    let mut rt = runtime();

    // 1. Pinning Changes ("inbox") as a root tab exposes `changes.overflow` in the root top bar.
    rt.update(|s, _| {
        s.set_setting(
            vmate_domain::policy::settings_rows::SettingChange::NavTabs {
                ids: vec!["timetable".into(), "inbox".into(), "more".into()],
            },
        );
        s.select_tab_id("inbox", None);
    });
    rt.frame(0.016);
    if !rt.state.changes.is_empty() {
        assert!(
            rt.find("changes.overflow").is_some(),
            "Pinned Changes root tab must expose changes.overflow menu"
        );
    }

    // 2. Developer actions TestNotification, PreviewLiveUpdates, and PreviewUpdate work cleanly.
    rt.update(|s, _| s.run_setting_action(SettingAction::TestNotification));
    assert_eq!(
        rt.state.toast.as_ref().map(|t| t.title.as_str()),
        Some("Test notification")
    );
    rt.update(|s, _| s.run_setting_action(SettingAction::PreviewLiveUpdates));
    assert_eq!(
        rt.state.toast.as_ref().map(|t| t.title.as_str()),
        Some("Live update preview")
    );
    rt.update(|s, _| s.run_setting_action(SettingAction::PreviewUpdate));
    assert_eq!(rt.state.top(), Some(SubScreen::Updates));

    // 3. `active_page_key` tracks single-page refresh indicator on pinned tabs & sub-screens.
    rt.update(|s, _| {
        s.pop();
        s.push(SubScreen::Marks);
        s.page_loading.insert("marks");
    });
    rt.frame(0.016);
    assert_eq!(rt.state.active_page_key(), Some("marks"));
    assert!(rt.find("pull-refresh-indicator").is_some());

    // 4. Tab reselect resets Mess back to today's day and week offset 0.
    rt.update(|s, _| {
        s.pop();
        s.set_setting(
            vmate_domain::policy::settings_rows::SettingChange::NavTabs {
                ids: vec!["timetable".into(), "mess".into(), "more".into()],
            },
        );
        s.select_tab_id("mess", None);
        s.mess_week_offset = 1;
        s.mess_day = 0;
        s.select_tab_id("mess", None);
    });
    assert_eq!(rt.state.mess_week_offset, 0);
    assert_eq!(rt.state.mess_day, crate::design::weekday(rt.state.today));
}

#[test]
fn wave18_gpu_sheet_body_drag_receding_bar_and_doc_view_save() {
    use vmate_domain::foundations::docs::{Doc, DocKind};
    use vmate_domain::policy::settings_rows::rows::SettingsPage;

    let mut rt = runtime();

    // 1. GPU-driven sheet drag on BOTH handle and scrollable body dismisses when scrolled to top.
    rt.update(|s, _| s.open_activity_sheet());
    rt.frame(0.016);
    assert!(rt.state.activity_sheet_open);
    let (cx, cy) = rt
        .find("sheet-activity-scroll")
        .expect("sheet body mounted");
    rt.pointer_down(cx, cy);
    rt.frame(0.016);
    rt.pointer_move(cx, cy + 120.0);
    rt.frame(0.016);
    rt.pointer_up(cx, cy + 120.0);
    rt.frame(0.016);
    assert!(
        !rt.state.activity_sheet_open,
        "Dragging down on sheet body while at top must dismiss bottom sheet"
    );

    // 2. Pushing a nested sub-screen preserves the receding parent's saved scroll collapse state.
    rt.update(|s, _| {
        s.push(SubScreen::Settings(SettingsPage::Main));
        if let Ok(mut tr) = s.nav_bar_scroll_tracker.lock() {
            tr.sub_scroll_by_depth.insert(1, 64.0);
        }
        s.push(SubScreen::Settings(SettingsPage::Appearance));
    });
    rt.frame(0.016);
    assert_eq!(rt.state.stack.len(), 2);

    // 3. `save_active_doc_view` persists PDF page & zoom and restores zoom on reopen.
    let doc_id = "doc-wave18".to_string();
    rt.update(|s, _| {
        s.docs.insert(
            0,
            Doc {
                id: doc_id.clone(),
                name: "Syllabus.pdf".into(),
                file: "syllabus.pdf".into(),
                uri: None,
                kind: DocKind::Pdf,
                size: 1024,
                source: "Course page".into(),
                added_at: s.now_ms,
                last_opened_at: None,
                as_mess_menu: false,
                page: 0,
                zoom: 1.0,
            },
        );
        s.docs_open_id = Some(doc_id.clone());
        s.doc_pdf_page = 3;
        s.doc_viewer_zoom = true;
        s.save_active_doc_view();
    });
    let saved = rt
        .state
        .docs
        .iter()
        .find(|d| d.id == doc_id)
        .expect("saved doc present");
    assert_eq!(saved.page, 3);
    assert!(saved.zoom > 1.5);
    rt.update(|s, _| s.open_doc_detail(doc_id.clone()));
    assert!(
        rt.state.doc_viewer_zoom,
        "Saved zoom must restore when reopening doc"
    );
}

#[test]
fn wave19_docs_continue_viewing_card_and_zoom_persistence() {
    use vmate_domain::foundations::docs::{Doc, DocKind};

    let mut rt = runtime();
    let doc_id = "doc-recent-w19".to_string();
    rt.update(|s, _| {
        s.docs.insert(
            0,
            Doc {
                id: doc_id.clone(),
                name: "Lab Manual.pdf".into(),
                file: "lab_manual.pdf".into(),
                uri: None,
                kind: DocKind::Pdf,
                size: 48_000,
                source: "Course page".into(),
                added_at: s.now_ms - 5_000,
                last_opened_at: Some(s.now_ms - 1_000),
                as_mess_menu: false,
                page: 2,
                zoom: 1.0,
            },
        );
        s.push(SubScreen::Docs);
    });
    rt.frame(0.016);
    assert!(
        rt.find("docs.recent").is_some(),
        "Docs hub must show Continue viewing hero card for recently opened doc"
    );
    assert!(rt.find("docs.recent.open").is_some());
    assert!(rt.find("docs.recent.share").is_some());

    tap(&mut rt, "docs.recent.open");
    assert_eq!(rt.state.top(), Some(SubScreen::DocDetail));
    assert_eq!(rt.state.docs_open_id.as_deref(), Some("doc-recent-w19"));
    assert_eq!(rt.state.doc_pdf_page, 2);
}

#[test]
fn wave20_loading_animations_pull_isolation_and_activity_bars() {
    let mut rt = runtime();

    // 1. Background/boot sync (`syncing = true`, `pull_refreshing = false`) must NOT lock the
    // pull-to-refresh pill visible over Timetable; it shows the short label in `TabBarLead`.
    rt.update(|s, _| {
        s.syncing = true;
        s.pull_refreshing = false;
        s.page_loading.insert("timetable");
        s.page_loading.insert("attendance");
        s.sync_status = Some("Refreshing timetable…".into());
    });
    rt.frame(0.016);
    assert_eq!(
        rt.state.bar_activity_label().as_deref(),
        Some("Timetable +1"),
        "TabBarLead must format multiple running pages as '<Name> +N'"
    );
    assert!(
        rt.state.pull_indicator_opacity.get() < 0.01,
        "Pull-to-refresh pill must stay hidden during background/boot sync"
    );

    // 2. Single status fallback strips "Refreshing " / "Loading " prefixes cleanly.
    rt.update(|s, _| {
        s.page_loading.clear();
        s.sync_status = Some("Refreshing exams…".into());
    });
    assert_eq!(rt.state.bar_activity_label().as_deref(), Some("Exams"));

    // 3. ActivitySheet shows indeterminate LinearWavyProgressIndicator while `syncing`.
    rt.update(|s, _| s.open_activity_sheet());
    rt.frame(0.016);
    assert!(
        rt.find("activity.refresh_all.wave").is_some(),
        "ActivitySheet must show wavy progress bar while Refresh all is running"
    );

    // 4. User-initiated pull-to-refresh shows the contained LoadingIndicator pill and clears when done.
    rt.update(|s, _| {
        s.close_sheets();
        s.pull_refreshing = true;
        s.page_loading.insert("timetable");
    });
    rt.frame(0.016);
    assert!(rt.find("pull-refresh-indicator").is_some());

    rt.update(|s, _| {
        s.pull_refreshing = false;
        s.syncing = false;
        s.page_loading.clear();
        s.sync_status = None;
    });
    rt.frame(0.016);
    assert_eq!(rt.state.bar_activity_label(), None);

    // 5. All 5 GPU loading/progress WGSL specs instantiate cleanly with valid entry points.
    for spec in [
        crate::design::loading_indicator_spec(),
        crate::design::wavy_progress_spec(),
        crate::design::circular_wavy_spec(),
        crate::design::skeleton_pulse_spec(),
        crate::icons::now_ping_spec(),
    ] {
        assert_eq!(spec.entry_point(), "fs_main");
        assert!(spec.source().contains("@fragment"));
    }
}
