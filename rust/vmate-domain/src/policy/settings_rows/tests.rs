use std::collections::BTreeMap;

use super::*;

#[test]
fn defaults_match_kotlin() {
    let s = Settings::default();
    assert!(!s.show_skip_advice);
    assert!(!s.calculated_insights);
    assert!(!s.storage_note_seen);
    assert_eq!(s.otp_source, None);
    assert!(s.haptics);
    assert!(!s.auto_refresh);
    assert!(!s.show_background_errors);
    assert!(s.semester_picker);
    assert_eq!(s.timetable_view, TimetableViewMode::Agenda);
    assert_eq!(s.theme_mode, ThemeMode::System);
    assert_eq!(s.color_choice, None);
    assert_eq!(s.design_config, None);
    assert!(s.od_marks.is_empty());
    assert!(!s.pure_black);
    assert_eq!(s.display_size, 100);
    assert_eq!(s.avatar_path, None);
    assert_eq!(
        s.nav_tabs,
        vec!["timetable", "attendance", "mess_or_exams", "more"]
    );
    assert!(!s.developer_enabled);
    assert!(!s.inspect_traffic);
    assert!(s.http_engine);
    assert!(!s.background_sync);
    assert!(!s.live_updates);
    assert!(!s.class_mode);
    assert!(!s.assistant);
    assert!(!s.calendar_sync);
    assert_eq!(s.setup, Setup::NotYet);
    assert_eq!(s.student, None);
    assert!(s.wrapped_seen.is_empty());
    assert!(s.wrapped_hide_grades.is_empty());
    assert!(!s.wrapped_hide_name);
    assert!(!s.wrapped_hide_hostel);
    assert_eq!(s.sync_hours, 12);
    assert_eq!(s.sync_health, SyncHealth::OK);
    assert_eq!(s.sync_course, None);
    assert!(s.notify_off.is_empty());
    assert!(s.live_updates_off.is_empty());
    assert!(s.tuned.is_empty());

    type ExpectedTunable = (
        TunableKey,
        &'static str,
        &'static str,
        &'static str,
        i32,
        i32,
        i32,
        &'static str,
    );
    let expected_tunables: &[ExpectedTunable] = &[
        (
            TunableKey::PageMaxAge,
            "dev_page_max_age_h",
            "Page max age",
            "h",
            6,
            1,
            168,
            "Older pages fetch again on open and on return",
        ),
        (
            TunableKey::JustFetched,
            "dev_just_fetched_min",
            "Just fetched",
            "min",
            10,
            0,
            120,
            "A page that finished this recently while away isn't fetched again",
        ),
        (
            TunableKey::CalendarMaxAge,
            "dev_calendar_max_age_h",
            "Calendar max age",
            "h",
            24,
            1,
            720,
            "The academic calendar fetches again when this old",
        ),
        (
            TunableKey::SweepMaxAge,
            "dev_sweep_max_age_h",
            "Background refresh age",
            "h",
            12,
            1,
            168,
            "Pages not on screen this old refresh in the open-app sweep",
        ),
        (
            TunableKey::SweepCooldown,
            "dev_sweep_cooldown_min",
            "Background refresh gap",
            "min",
            15,
            0,
            1440,
            "At most one sweep in this long",
        ),
        (
            TunableKey::SweepQuick,
            "dev_sweep_quick_s",
            "Quick fetch",
            "s",
            2,
            1,
            60,
            "A sweep starts only after a page fetch this fast",
        ),
        (
            TunableKey::SlowPage,
            "dev_slow_page_s",
            "Background page timeout",
            "s",
            5,
            1,
            120,
            "A slower page stops the sweep",
        ),
        (
            TunableKey::FetchLanes,
            "dev_fetch_lanes",
            "Pages at once",
            "pages",
            10,
            2,
            40,
            "Page fetches that run at the same time at first; quick fetches add one, a failed or slow one halves it",
        ),
        (
            TunableKey::SlowFetch,
            "dev_slow_fetch_s",
            "Slow link",
            "s",
            4,
            1,
            60,
            "A page fetch this slow halves the pages at once; when recent ones are, the sweep waits",
        ),
        (
            TunableKey::QueueDrop,
            "dev_queue_drop_s",
            "Waiting fetch limit",
            "s",
            60,
            5,
            600,
            "An automatic fetch for a page left behind is dropped after waiting this long",
        ),
        (
            TunableKey::VtopTimeout,
            "dev_vtop_timeout_s",
            "VTOP request timeout",
            "s",
            30,
            5,
            180,
            "One VTOP request, from the next launch",
        ),
        (
            TunableKey::SessionReuse,
            "dev_session_reuse_min",
            "VTOP sign-in reuse",
            "min",
            0,
            0,
            10_080,
            "A saved sign-in older than this signs in again at launch; 0: any age",
        ),
        (
            TunableKey::OtpPoll,
            "dev_otp_poll_s",
            "OTP check interval (fallback)",
            "s",
            2,
            1,
            30,
            "How often the OTP prompt checks Gmail, or forwarded mail when the server can't push it",
        ),
        (
            TunableKey::SessionAnswer,
            "dev_session_answer_s",
            "Sign-in request timeout",
            "s",
            15,
            3,
            60,
            "How long this phone tries to answer a connected app's sign-in request",
        ),
        (
            TunableKey::CookieAsk,
            "dev_cookie_ask_s",
            "Sign-in approval wait",
            "s",
            60,
            10,
            300,
            "How long the sign-in approval prompt waits before automatically cancelling",
        ),
        (
            TunableKey::SyncBiometricDays,
            "dev_sync_bio_days",
            "Biometric days per sync",
            "days",
            3,
            0,
            7,
            "Recent days not final in the cache, newest first; 0 turns it off",
        ),
        (
            TunableKey::CampusFetchGap,
            "dev_campus_gap_s",
            "Campus fetch gap",
            "s",
            3,
            0,
            30,
            "Pause between biometric days in the Wrapped fetch",
        ),
        (
            TunableKey::CampusFetchAtOnce,
            "dev_campus_at_once",
            "Campus fetch at once",
            "days",
            2,
            1,
            3,
            "Biometric days the Wrapped fetch asks VTOP for at the same time",
        ),
        (
            TunableKey::WrappedRefetch,
            "dev_wrapped_refetch_h",
            "Wrapped refetch age",
            "h",
            12,
            1,
            168,
            "Pages with nothing posted yet fetch again for Wrapped when this old",
        ),
        (
            TunableKey::ProofTimeout,
            "dev_proof_bg_timeout_s",
            "Account verification timeout",
            "s",
            90,
            20,
            300,
            "Background account verification gives up after this long and retries next time you open the app",
        ),
        (
            TunableKey::ProofOnCellular,
            "dev_proof_cellular",
            "Verify account on mobile data",
            "on",
            0,
            0,
            1,
            "1: allow background account verification after sign-in to run on mobile data too",
        ),
        (
            TunableKey::QueueUserWeight,
            "dev_queue_user_pts",
            "User fetch bonus",
            "pts",
            2000,
            0,
            10_000,
            "Priority bonus for runs the student asked for",
        ),
        (
            TunableKey::QueueShownWeight,
            "dev_queue_shown_pts",
            "On-screen bonus",
            "pts",
            300,
            0,
            2000,
            "Priority bonus while the page is on screen",
        ),
        (
            TunableKey::QueueScreenWeight,
            "dev_queue_screen_pts",
            "Screen fetch priority",
            "pts",
            100,
            0,
            1000,
            "Base priority for fetches started by a screen",
        ),
        (
            TunableKey::QueueSyncWeight,
            "dev_queue_sync_pts",
            "Sync priority",
            "pts",
            60,
            0,
            1000,
            "Base priority for Fetch all and background sync",
        ),
        (
            TunableKey::QueueSweepWeight,
            "dev_queue_sweep_pts",
            "Sweep priority",
            "pts",
            40,
            0,
            1000,
            "Base priority for the open-app stale-page sweep",
        ),
        (
            TunableKey::QueueHistoryWeight,
            "dev_queue_history_pts",
            "History sync priority",
            "pts",
            20,
            0,
            1000,
            "Base priority for background class-history refreshes",
        ),
        (
            TunableKey::QueueWaiterWeight,
            "dev_queue_waiter_pts",
            "Waiter bonus",
            "pts",
            20,
            0,
            500,
            "Priority bonus per caller currently waiting on a fetch",
        ),
        (
            TunableKey::QueueAgeWeight,
            "dev_queue_age_pts",
            "Queue age bonus",
            "pts/s",
            1,
            0,
            100,
            "Priority gained per second waited so background runs don't starve",
        ),
        (
            TunableKey::FetchLanesMin,
            "dev_fetch_lanes_min",
            "Fewest pages at once",
            "pages",
            2,
            1,
            40,
            "Failed or slow fetches never halve the pages at once below this",
        ),
        (
            TunableKey::FetchLanesMax,
            "dev_fetch_lanes_max",
            "Most pages at once",
            "pages",
            40,
            1,
            40,
            "Quick fetches never raise the pages at once above this",
        ),
    ];

    let all = tunables();
    assert_eq!(all.len(), expected_tunables.len());
    for (info, &(key, pref_key, title, unit, default, min, max, note)) in
        all.iter().zip(expected_tunables)
    {
        assert_eq!(info.key, key);
        assert_eq!(info.pref_key, pref_key);
        assert_eq!(info.title, title);
        assert_eq!(info.unit, unit);
        assert_eq!(info.default, default);
        assert_eq!(info.min, min);
        assert_eq!(info.max, max);
        assert_eq!(info.note, note);
        assert_eq!(s.tunable(key), default);
    }
}
#[test]
fn stored_roundtrip() {
    let stored = StoredSettings {
        show_skip_advice: true,
        calculated_insights: true,
        storage_note_seen: true,
        otp_source: Some(OtpSource::Forwarding),
        haptics: false,
        auto_refresh: true,
        show_background_errors: true,
        timetable_view: TimetableViewMode::Weekly,
        theme_mode: ThemeMode::Light,
        color_choice: Some("wallpaper".into()),
        pure_black: true,
        display_size: 110,
        avatar_path: Some("/a/b.jpg".into()),
        nav_tabs: vec!["attendance".into(), "more".into()],
        developer_enabled: true,
        inspect_traffic: true,
        http_engine: false,
        background_sync: true,
        live_updates: true,
        class_mode: true,
        assistant: true,
        calendar_sync: true,
        onboarded: true,
        onboarding_pending: false,
        student: Some("22BCE1234".into()),
        wrapped_seen: vec!["AP1".into()],
        wrapped_hide_grades: vec!["AP2".into()],
        wrapped_hide_name: true,
        wrapped_hide_hostel: true,
        sync_hours: 24,
        sync_paused: Some("gmail_reconnect".into()),
        sync_otp_misses: 0,
        sync_course: Some("MAT1001".into()),
        notify_off: vec![ChangeKind::Calendar],
        live_updates_off: vec![LiveUpdateKind::Exams],
        tuned: BTreeMap::from([("dev_fetch_lanes".into(), 3)]),
        vtop_compact: false,
        vtop_desktop: true,
        semester_picker: false,
        outing_contact: Some("9876543210".into()),
        download_folder: DownloadFolder::Chosen {
            uri: "content://tree/1".into(),
        },
        design_config: Some(r#"{"v":1,"preset":"liquid_glass"}"#.into()),
        od_marks: vec![OdMark {
            course_key: "CSE2007.theory".into(),
            day: 20_635,
            slot: "A1".into(),
            start: Some(540),
        }],
        ..StoredSettings::default()
    };
    let json = serde_json::to_string(&stored).unwrap();
    let parsed: StoredSettings = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, stored);

    // An empty JSON object reads back as defaults (forward/backward compatibility).
    let empty: StoredSettings = serde_json::from_str("{}").unwrap();
    assert_eq!(Settings::from(empty), Settings::default());
}

#[test]
fn live_update_kinds_switch_on_their_own_under_live_updates() {
    let mut s = Settings::default();
    // Off with Live updates off, whatever the kinds say.
    for kind in LiveUpdateKind::ALL {
        assert!(!s.live_update_enabled(kind));
    }
    s.apply(SettingChange::LiveUpdates { value: true });
    for kind in LiveUpdateKind::ALL {
        assert!(s.live_update_enabled(kind), "{kind:?}");
    }
    s.apply(SettingChange::LiveUpdate {
        kind: LiveUpdateKind::Outings,
        on: false,
    });
    s.apply(SettingChange::LiveUpdate {
        kind: LiveUpdateKind::Timetable,
        on: false,
    });
    // Twice off stays one entry, sorted.
    s.apply(SettingChange::LiveUpdate {
        kind: LiveUpdateKind::Outings,
        on: false,
    });
    assert_eq!(
        s.live_updates_off,
        [LiveUpdateKind::Timetable, LiveUpdateKind::Outings]
    );
    assert!(s.live_update_enabled(LiveUpdateKind::Exams));
    assert!(!s.live_update_enabled(LiveUpdateKind::Timetable));
    // Live updates off and on again keeps the kinds' choices.
    s.apply(SettingChange::LiveUpdates { value: false });
    s.apply(SettingChange::LiveUpdates { value: true });
    assert!(!s.live_update_enabled(LiveUpdateKind::Outings));
    s.apply(SettingChange::LiveUpdate {
        kind: LiveUpdateKind::Outings,
        on: true,
    });
    assert_eq!(s.live_updates_off, [LiveUpdateKind::Timetable]);
}

#[test]
fn live_updates_off_saves_deduped_and_older_settings_read_all_on() {
    let s = Settings {
        live_updates: true,
        live_updates_off: vec![
            LiveUpdateKind::Outings,
            LiveUpdateKind::Exams,
            LiveUpdateKind::Outings,
        ],
        ..Settings::default()
    };
    let json = serde_json::to_value(StoredSettings::from(&s)).unwrap();
    assert_eq!(
        json["live_updates_off"],
        serde_json::json!(["Exams", "Outings"])
    );
    let back = Settings::from(serde_json::from_value::<StoredSettings>(json).unwrap());
    assert_eq!(
        back.live_updates_off,
        [LiveUpdateKind::Exams, LiveUpdateKind::Outings]
    );
    // Saved before the kinds had switches: every kind shows.
    let old: StoredSettings =
        serde_json::from_str(r#"{"live_updates": true, "notify_off": ["Marks"]}"#).unwrap();
    let old = Settings::from(old);
    assert!(old.live_updates_off.is_empty());
    for kind in LiveUpdateKind::ALL {
        assert!(old.live_update_enabled(kind));
    }
}

#[test]
fn od_marks_add_up_and_clear() {
    let mark = |day| OdMark {
        course_key: "CSE2007.theory".into(),
        day,
        slot: "A1".into(),
        start: Some(540),
    };
    let set = |s: &mut Settings, days: &[i32], on| {
        s.apply(SettingChange::OdMarked {
            marks: days.iter().copied().map(mark).collect(),
            on,
        });
    };
    let mut s = Settings::default();
    // Two quick taps: neither carries the list, so the second can't undo the first.
    set(&mut s, &[10], true);
    set(&mut s, &[11, 10], true);
    assert_eq!(s.od_marks, [mark(10), mark(11)]);
    // VTOP posts 10 just before a tap unmarks its day: the tap marks nothing.
    set(&mut s, &[10], false);
    set(&mut s, &[10, 12], false);
    assert_eq!(s.od_marks, [mark(11)]);
    s.apply(SettingChange::ForgetStudent);
    assert!(s.od_marks.is_empty());
}
