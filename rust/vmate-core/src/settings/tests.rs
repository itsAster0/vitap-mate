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
        store.set(SettingChange::LiveUpdate {
            kind: LiveUpdateKind::Exams,
            on: false,
        });
    }
    // The shell heard each change.
    assert_eq!(shell.view().version, 5);
    assert_eq!(shell.view().settings.theme_mode, ThemeMode::Dark);

    let reopened = SettingsStore::open(path);
    let s = reopened.get();
    assert_eq!(s.theme_mode, ThemeMode::Dark);
    assert_eq!(s.nav_tabs, vec!["marks", "exams", "more"]);
    assert_eq!(s.notify_off, vec![ChangeKind::Marks]);
    assert_eq!(s.live_updates_off, vec![LiveUpdateKind::Exams]);
    assert_eq!(s.tunable(TunableKey::PageMaxAge), 24);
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
