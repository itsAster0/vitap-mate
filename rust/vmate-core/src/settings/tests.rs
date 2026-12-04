use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use super::*;
use vmate_domain::foundations::session_phase::Setup;
use vmate_domain::policy::settings_rows::*;
use vmate_domain::policy::sync_health::{PauseReason, SyncHealth};
use vtop_analytics::changes_diff::ChangeKind;

fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("vmate-core-settings-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn import_reads_flutter_keys() {
    let dir = scratch("import-all");
    let store = SettingsStore::open(dir.to_string_lossy().into_owned());
    assert!(store.needs_import());

    let mut prefs = HashMap::from([
        (
            "settings_show_skip_advice".into(),
            PrefValue::Bool { value: true },
        ),
        (
            "settings_calculated_insights".into(),
            PrefValue::Bool { value: true },
        ),
        (
            "settings_storage_note_seen".into(),
            PrefValue::Bool { value: true },
        ),
        (
            "settings_otp_source".into(),
            PrefValue::Str {
                value: "gmail".into(),
            },
        ),
        ("settings_haptics".into(), PrefValue::Bool { value: false }),
        (
            "settings_auto_refresh".into(),
            PrefValue::Bool { value: false },
        ),
        (
            "settings_show_background_errors".into(),
            PrefValue::Bool { value: true },
        ),
        (
            "settings_timetable_view_mode".into(),
            PrefValue::Str {
                value: "weekly".into(),
            },
        ),
        (
            "settings_theme_mode".into(),
            PrefValue::Str {
                value: "dark".into(),
            },
        ),
        (
            "settings_colors".into(),
            PrefValue::Str {
                value: "Ocean".into(),
            },
        ),
        (
            "settings_pure_black".into(),
            PrefValue::Bool { value: true },
        ),
        ("settings_display_size".into(), PrefValue::Int { value: 90 }),
        (
            "settings_avatar_path".into(),
            PrefValue::Str {
                value: "/data/avatar.png".into(),
            },
        ),
        (
            "settings_nav_tabs".into(),
            PrefValue::Str {
                value: "marks,timetable,more".into(),
            },
        ),
        ("dev_always_show".into(), PrefValue::Bool { value: true }),
        (
            "dev_inspect_traffic".into(),
            PrefValue::Bool { value: true },
        ),
        ("dev_http_engine".into(), PrefValue::Bool { value: false }),
        (
            "settings_background_sync".into(),
            PrefValue::Bool { value: true },
        ),
        (
            "settings_live_updates".into(),
            PrefValue::Bool { value: true },
        ),
        (
            "settings_class_mode".into(),
            PrefValue::Bool { value: true },
        ),
        ("settings_assistant".into(), PrefValue::Bool { value: true }),
        (
            "settings_calendar_sync".into(),
            PrefValue::Bool { value: true },
        ),
        ("settings_onboarded".into(), PrefValue::Bool { value: true }),
        (
            "settings_onboarding_pending".into(),
            PrefValue::Bool { value: true },
        ),
        (
            "settings_student".into(),
            PrefValue::Str {
                value: "22BCE0001".into(),
            },
        ),
        (
            "settings_wrapped_seen".into(),
            PrefValue::StrSet {
                values: vec!["AP1".into(), "AP2".into()],
            },
        ),
        (
            "settings_wrapped_hide_grades".into(),
            PrefValue::StrSet {
                values: vec!["AP1".into()],
            },
        ),
        (
            "settings_wrapped_hide_name".into(),
            PrefValue::Bool { value: true },
        ),
        (
            "settings_wrapped_hide_hostel".into(),
            PrefValue::Bool { value: true },
        ),
        ("settings_sync_hours".into(), PrefValue::Int { value: 12 }),
        (
            "settings_sync_paused".into(),
            PrefValue::Str {
                value: "no_code".into(),
            },
        ),
        (
            "settings_sync_otp_misses".into(),
            PrefValue::Int { value: 1 },
        ),
        (
            "settings_sync_course".into(),
            PrefValue::Str {
                value: "CSE1001".into(),
            },
        ),
        (
            "settings_notify_attendance".into(),
            PrefValue::Bool { value: false },
        ),
        (
            "settings_notify_marks".into(),
            PrefValue::Bool { value: true },
        ),
        (
            "settings_notify_exams".into(),
            PrefValue::Bool { value: false },
        ),
        ("dev_page_max_age_h".into(), PrefValue::Int { value: 12 }),
        ("dev_fetch_lanes".into(), PrefValue::Int { value: 4 }),
        ("dev_proof_cellular".into(), PrefValue::Int { value: 1 }),
    ]);

    let s = store.import(prefs.clone()).unwrap();
    assert!(!store.needs_import());
    assert!(s.show_skip_advice);
    assert!(s.calculated_insights);
    assert!(s.storage_note_seen);
    assert_eq!(s.otp_source, Some(OtpSource::Gmail));
    assert!(!s.haptics);
    assert!(!s.auto_refresh);
    assert!(s.show_background_errors);
    assert_eq!(s.timetable_view, TimetableViewMode::Weekly);
    assert_eq!(s.theme_mode, ThemeMode::Dark);
    assert_eq!(s.color_choice.as_deref(), Some("Ocean"));
    assert!(s.pure_black);
    assert_eq!(s.display_size, 90);
    assert_eq!(s.avatar_path.as_deref(), Some("/data/avatar.png"));
    assert_eq!(s.nav_tabs, vec!["marks", "timetable", "more"]);
    assert!(s.developer_enabled);
    assert!(s.inspect_traffic);
    assert!(!s.http_engine);
    assert!(s.background_sync);
    assert!(s.live_updates);
    assert!(s.class_mode);
    assert!(s.assistant);
    assert!(s.calendar_sync);
    assert_eq!(s.setup, Setup::Done);
    assert_eq!(s.student.as_deref(), Some("22BCE0001"));
    assert_eq!(s.wrapped_seen, vec!["AP1", "AP2"]);
    assert_eq!(s.wrapped_hide_grades, vec!["AP1"]);
    assert!(s.wrapped_hide_name);
    assert!(s.wrapped_hide_hostel);
    assert_eq!(s.sync_hours, 12);
    assert_eq!(
        s.sync_health,
        SyncHealth::Paused {
            reason: PauseReason::NoCode
        }
    );
    assert_eq!(s.sync_course.as_deref(), Some("CSE1001"));
    assert_eq!(
        s.notify_off,
        vec![ChangeKind::Attendance, ChangeKind::Exams]
    );
    assert_eq!(s.tunable(TunableKey::PageMaxAge), 12);
    assert_eq!(s.tunable(TunableKey::FetchLanes), 4);
    assert_eq!(s.tunable(TunableKey::ProofOnCellular), 1);

    // Dynamic color migration: when settings_colors is absent, settings_dynamic_color=true becomes "wallpaper".
    let dir2 = scratch("import-dynamic");
    let store2 = SettingsStore::open(dir2.to_string_lossy().into_owned());
    prefs.remove("settings_colors");
    prefs.insert(
        "settings_dynamic_color".into(),
        PrefValue::Bool { value: true },
    );
    prefs.remove("settings_sync_paused");
    let s2 = store2.import(prefs).unwrap();
    assert_eq!(s2.color_choice.as_deref(), Some("wallpaper"));
    assert_eq!(s2.sync_health, SyncHealth::Active { otp_misses: 1 });

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&dir2);
}

#[test]
fn import_ignores_unknown_and_wrong_typed_keys() {
    let dir = scratch("import-wrong");
    let store = SettingsStore::open(dir.to_string_lossy().into_owned());
    let prefs = HashMap::from([
        ("unknown_key".into(), PrefValue::Str { value: "x".into() }),
        ("settings_haptics".into(), PrefValue::Int { value: 0 }),
        (
            "settings_display_size".into(),
            PrefValue::Str { value: "90".into() },
        ),
        ("settings_sync_hours".into(), PrefValue::Int { value: 999 }),
        (
            "settings_timetable_view_mode".into(),
            PrefValue::Str {
                value: "daily".into(),
            },
        ),
        (
            "settings_theme_mode".into(),
            PrefValue::Bool { value: true },
        ),
        (
            "settings_otp_source".into(),
            PrefValue::Str {
                value: "sms".into(),
            },
        ),
        ("dev_fetch_lanes".into(), PrefValue::Float { value: 2.0 }),
        (
            "settings_wrapped_seen".into(),
            PrefValue::Long { value: 42 },
        ),
    ]);
    let s = store.import(prefs).unwrap();
    assert_eq!(s, Settings::default());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn tunable_clamps_to_range() {
    let dir = scratch("tunable-clamp");
    let store = SettingsStore::open(dir.to_string_lossy().into_owned());
    let s = store.set(SettingChange::Tunable {
        key: TunableKey::FetchLanes,
        value: Some(99),
    });
    assert_eq!(s.tunable(TunableKey::FetchLanes), 40);
    let s = store.set(SettingChange::Tunable {
        key: TunableKey::FetchLanes,
        value: Some(-5),
    });
    assert_eq!(s.tunable(TunableKey::FetchLanes), 2);
    // Setting to default drops the override.
    let s = store.set(SettingChange::Tunable {
        key: TunableKey::FetchLanes,
        value: Some(10),
    });
    assert_eq!(s.tunable(TunableKey::FetchLanes), 10);
    assert!(!s.tuned.contains_key(&TunableKey::FetchLanes));
    // Setting to None resets to default.
    store.set(SettingChange::Tunable {
        key: TunableKey::SlowPage,
        value: Some(20),
    });
    let s = store.set(SettingChange::Tunable {
        key: TunableKey::SlowPage,
        value: None,
    });
    assert_eq!(s.tunable(TunableKey::SlowPage), 5);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn set_persists_then_reopen_reads_it() {
    let dir = scratch("persist");
    let path = dir.to_string_lossy().into_owned();
    let shell = Arc::new(ShellHub::default());
    {
        let store = SettingsStore::open(path.clone());
        store.watch(&shell);
        store.set(SettingChange::ThemeMode {
            value: ThemeMode::Dark,
        });
        store.set(SettingChange::NavTabs {
            ids: vec!["marks".into(), "exams".into()],
        });
        store.set(SettingChange::Notifies {
            kind: ChangeKind::Marks,
            on: false,
        });
        store.set(SettingChange::Tunable {
            key: TunableKey::PageMaxAge,
            value: Some(24),
        });
    }
    // The shell heard each change.
    assert_eq!(shell.view().version, 4);
    assert_eq!(shell.view().settings.theme_mode, ThemeMode::Dark);

    let reopened = SettingsStore::open(path);
    assert!(!reopened.needs_import());
    let s = reopened.get();
    assert_eq!(s.theme_mode, ThemeMode::Dark);
    assert_eq!(s.nav_tabs, vec!["marks", "exams", "more"]);
    assert_eq!(s.notify_off, vec![ChangeKind::Marks]);
    assert_eq!(s.tunable(TunableKey::PageMaxAge), 24);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn import_failure_leaves_no_file() {
    let dir = scratch("import-fail");
    // Block settings.json with a non-empty directory so atomic rename fails.
    let blocked = dir.join("settings.json");
    fs::create_dir(&blocked).unwrap();
    fs::write(blocked.join("keep"), "x").unwrap();

    let store = SettingsStore::open(dir.to_string_lossy().into_owned());
    assert!(store.needs_import());
    let res = store.import(HashMap::from([(
        "settings_theme_mode".into(),
        PrefValue::Str {
            value: "dark".into(),
        },
    )]));
    assert!(res.is_err());
    assert!(store.needs_import());
    assert_eq!(store.get().theme_mode, ThemeMode::System);
    // No temporary files left behind.
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn forget_student_clears_student_fields_and_keeps_device_prefs() {
    let dir = scratch("forget-student");
    let store = SettingsStore::open(dir.to_string_lossy().into_owned());
    store.set(SettingChange::ThemeMode {
        value: ThemeMode::Dark,
    });
    store.set(SettingChange::OtpSource {
        value: Some(OtpSource::Gmail),
    });
    store.set(SettingChange::BackgroundSync { value: true });
    store.set(SettingChange::SyncHealth {
        value: SyncHealth::Paused {
            reason: PauseReason::NoCode,
        },
    });
    store.set(SettingChange::SyncCourse {
        value: Some("CSE1001".into()),
    });
    store.set(SettingChange::WrappedSeen {
        ids: vec!["AP1".into()],
    });
    store.set(SettingChange::WrappedHideGrades {
        ids: vec!["AP1".into()],
    });
    store.set(SettingChange::WrappedHideName { value: true });
    store.set(SettingChange::WrappedHideHostel { value: true });
    store.set(SettingChange::StorageNoteSeen { value: true });
    store.set(SettingChange::Student {
        value: Some("22BCE0001".into()),
    });

    let s = store.set(SettingChange::ForgetStudent);
    assert_eq!(s.theme_mode, ThemeMode::Dark);
    assert_eq!(s.otp_source, None);
    assert!(!s.background_sync);
    assert_eq!(s.sync_health, SyncHealth::Active { otp_misses: 0 });
    assert_eq!(s.sync_course, None);
    assert!(s.wrapped_seen.is_empty());
    assert!(s.wrapped_hide_grades.is_empty());
    assert!(!s.wrapped_hide_name);
    assert!(!s.wrapped_hide_hostel);
    assert!(!s.storage_note_seen);
    assert_eq!(s.student, None);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn legacy_prefs_land_over_saved_settings() {
    let dir = scratch("legacy");
    let store = SettingsStore::open(dir.to_string_lossy().into_owned());
    store.set(SettingChange::Haptics { value: false });
    let s = store
        .import_legacy(HashMap::from([
            (
                "settings/settings_vtop_compact_mode".into(),
                PrefValue::Bool { value: false },
            ),
            (
                "settings/outing_contact_number".into(),
                PrefValue::Str {
                    value: "9876543210".into(),
                },
            ),
            ("downloads/asked".into(), PrefValue::Bool { value: true }),
        ]))
        .unwrap();
    assert!(!s.haptics && !s.vtop_compact && !s.vtop_desktop);
    assert_eq!(s.outing_contact.as_deref(), Some("9876543210"));
    assert_eq!(s.download_folder, DownloadFolder::Default);
    let s = store
        .import_legacy(HashMap::from([(
            "downloads/tree".into(),
            PrefValue::Str {
                value: "content://tree/1".into(),
            },
        )]))
        .unwrap();
    assert_eq!(
        s.download_folder,
        DownloadFolder::Chosen {
            uri: "content://tree/1".into()
        }
    );
    assert_eq!(store.set(SettingChange::ForgetStudent).outing_contact, None);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn open_shares_live_instance_so_core_sees_updates() {
    let dir = scratch("shared-live");
    let path = dir.to_string_lossy().into_owned();
    let store_a = SettingsStore::open(path.clone());
    let store_b = SettingsStore::open(path);
    store_a.set(SettingChange::AutoRefresh { value: false });
    assert!(!store_b.get().auto_refresh);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn set_failure_leaves_in_memory_state_unchanged_and_set_many_coalesces() {
    let dir = scratch("set-fail");
    let blocked = dir.join("settings.json");
    fs::create_dir(&blocked).unwrap();
    fs::write(blocked.join("keep"), "x").unwrap();

    let store = SettingsStore::open(dir.to_string_lossy().into_owned());
    let got = store.set(SettingChange::ThemeMode {
        value: ThemeMode::Dark,
    });
    assert_eq!(got.theme_mode, ThemeMode::System);
    assert_eq!(store.get().theme_mode, ThemeMode::System);
    let _ = fs::remove_dir_all(&dir);

    let dir2 = scratch("set-many");
    let shell = Arc::new(ShellHub::default());
    let store2 = SettingsStore::open(dir2.to_string_lossy().into_owned());
    store2.watch(&shell);
    let s = store2.set_many([
        SettingChange::Setup {
            value: Setup::Pending,
        },
        SettingChange::Setup { value: Setup::Done },
    ]);
    assert_eq!(s.setup, Setup::Done);
    assert_eq!(shell.view().version, 1, "coalesced into one shell update");
    let _ = fs::remove_dir_all(&dir2);
}

#[test]
fn open_with_fs_is_isolated_from_process_global_stores() {
    use crate::store::fs::InMemoryFs;

    let same_path = PathBuf::from("/sim/isolated-settings");
    let fs_a = Arc::new(InMemoryFs::new());
    let fs_b = Arc::new(InMemoryFs::new());

    let store_a = SettingsStore::open_with_fs(same_path.clone(), fs_a);
    let store_b = SettingsStore::open_with_fs(same_path, fs_b);

    store_a.set(SettingChange::ThemeMode {
        value: ThemeMode::Dark,
    });
    assert_eq!(store_a.get().theme_mode, ThemeMode::Dark);
    assert_eq!(
        store_b.get().theme_mode,
        ThemeMode::System,
        "isolated stores on the same virtual path must not share global STORES state"
    );
}
