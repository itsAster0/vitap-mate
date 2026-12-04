//! On-disk upgrade-compatibility tests locking realistic v3.2.4 JSON/JSONL payloads across
//! `filesDir` and `cacheDir` so refactors never break existing installs or lose user data.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use vmate_shared::{device_sig, mail_seal};
use vtop_client::types::PersistedVtopSession;

use crate::host::CookiePort;
use crate::inspector::LogView;
use crate::pages::changes::FILE as CHANGES_FILE;
use crate::remote::consent::FILE as CONSENT_FILE;
use crate::remote::forwarding::FILE as FORWARDING_FILE;
use crate::remote::regno::FILE as REGNO_FILE;
use crate::settings::SettingsStore;
use crate::store::account::{Opening, PasswordCipher, Sealing};
use crate::store::cookies::Shared as SharedCookieSlot;
use crate::{ACCOUNT, Core, SELECTED, SEMESTERS, SESSION, Shared};
use vmate_domain::account::AccountStatus;
use vmate_domain::account::RejectedBy;
use vmate_domain::account::SemesterState;
use vmate_domain::account::Standing;
use vmate_domain::forwarding::ConfirmBy;
use vmate_domain::forwarding::Forwarding;
use vmate_domain::forwarding::ForwardingReadiness;
use vmate_domain::forwarding::SetupStep;
use vmate_domain::foundations::docs::{DocKind, DocSort};
use vmate_domain::foundations::session_phase::Setup;
use vmate_domain::policy::consent::CookieKind;
use vmate_domain::policy::consent::RegnoSharing;
use vmate_domain::policy::settings_rows::MealWindow;
use vmate_domain::policy::settings_rows::{
    DownloadFolder, OtpSource, ThemeMode, TimetableViewMode, TunableKey,
};
use vmate_domain::policy::sync_health::{PauseReason, SyncHealth};
use vtop_analytics::changes_diff::ChangeKind;

static SEQ: AtomicU64 = AtomicU64::new(0);

/// Isolated `(files_dir, cache_dir)` pair removed on drop.
struct UpgradeDir {
    root: PathBuf,
    files: PathBuf,
    cache: PathBuf,
}

impl UpgradeDir {
    fn new(name: &str) -> Self {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "vmate-core-upgrade-{name}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let files = root.join("files");
        let cache = root.join("cache");
        fs::create_dir_all(&files).unwrap();
        fs::create_dir_all(&cache).unwrap();
        Self { root, files, cache }
    }

    fn write_file(&self, rel: &str, content: &str) {
        let path = self.files.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    fn write_cache(&self, rel: &str, content: &str) {
        let path = self.cache.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    fn open(&self, shared: Shared) -> Arc<Core> {
        Core::open(
            "upgrade-test".into(),
            self.files.to_string_lossy().into_owned(),
            self.cache.to_string_lossy().into_owned(),
            shared,
        )
        .unwrap()
    }
}

impl Drop for UpgradeDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Deterministic test cipher matching Android Keystore's contract (reverses plaintext behind a tag).
struct TestCipher(&'static str);

impl PasswordCipher for TestCipher {
    fn seal(&self, plain: String) -> Sealing {
        Sealing::Sealed {
            sealed: format!("{}:{}", self.0, plain.chars().rev().collect::<String>()),
        }
    }

    fn open(&self, sealed: String) -> Opening {
        match sealed
            .strip_prefix(self.0)
            .and_then(|rest| rest.strip_prefix(':'))
        {
            Some(rev) => Opening::Opened {
                plain: rev.chars().rev().collect(),
            },
            None => Opening::WrongKey,
        }
    }
}

/// In-memory `CookiePort` double recording cookie migrations from legacy `session.json`.
#[derive(Default)]
struct TestCookies {
    stored: Mutex<Vec<String>>,
    cleared: Mutex<u32>,
    flushed: Mutex<u32>,
}

impl CookiePort for TestCookies {
    fn cookie(&self, _url: String) -> Option<String> {
        let stored = self.stored.lock().unwrap();
        (!stored.is_empty()).then(|| stored.join("; "))
    }

    fn set_cookies(&self, _url: String, set_cookies: Vec<String>) {
        self.stored.lock().unwrap().extend(set_cookies);
    }

    fn clear(&self) {
        self.stored.lock().unwrap().clear();
        *self.cleared.lock().unwrap() += 1;
    }

    fn flush(&self) {
        *self.flushed.lock().unwrap() += 1;
    }
}

#[test]
fn account_json_legacy_plaintext_upgrades_and_opens_without_data_loss() {
    let dir = UpgradeDir::new("account-plain");
    dir.write_file(
        ACCOUNT,
        r#"{"username":"22BCE0001","password":"v3-plain-password","registration_number":"22BCE0001"}"#,
    );

    let core = dir.open(Shared {
        cipher: Some(Arc::new(TestCipher("k1"))),
        ..Shared::default()
    });

    assert_eq!(core.signed_in_user("f".into()), Some("22BCE0001".into()));
    let saved = core.saved_account("f".into()).unwrap();
    assert_eq!(saved.username, "22BCE0001");
    assert_eq!(saved.registration_number, Some("22BCE0001".into()));
    assert_eq!(
        core.saved_password("f".into()),
        Some("v3-plain-password".into())
    );
    assert_eq!(
        core.account_status(),
        AccountStatus::SignedIn {
            username: "22BCE0001".into(),
            standing: Standing::Good,
        }
    );

    // Core::open must have sealed the plaintext password in place.
    let on_disk = fs::read_to_string(dir.files.join(ACCOUNT)).unwrap();
    assert!(!on_disk.contains("v3-plain-password"));
    assert!(on_disk.contains("\"sealed\":\"k1:"));
}

#[test]
fn account_json_sealed_opens_with_standing_flags_preserved() {
    let dir = UpgradeDir::new("account-sealed");
    let reversed: String = "sealed-v324-pass".chars().rev().collect();
    dir.write_file(
        ACCOUNT,
        &format!(
            r#"{{"username":"22BCE0002","sealed":"k1:{reversed}","registration_number":"22BCE0002","server_rejected":true}}"#
        ),
    );

    let core = dir.open(Shared {
        cipher: Some(Arc::new(TestCipher("k1"))),
        ..Shared::default()
    });

    assert_eq!(core.signed_in_user("f".into()), Some("22BCE0002".into()));
    assert_eq!(
        core.saved_password("f".into()),
        Some("sealed-v324-pass".into())
    );
    assert_eq!(
        core.account_status(),
        AccountStatus::SignedIn {
            username: "22BCE0002".into(),
            standing: Standing::PasswordRejected {
                by: RejectedBy::Server,
            },
        }
    );
}

#[test]
fn session_json_legacy_with_cookies_migrates_to_shared_store_and_current_opens_cleanly() {
    // 1. Legacy session.json carrying cookies directly in the file.
    let legacy_dir = UpgradeDir::new("session-legacy");
    legacy_dir.write_file(
        ACCOUNT,
        r#"{"username":"22BCE0001","password":"pw","registration_number":"22BCE0001"}"#,
    );
    legacy_dir.write_file(
        SESSION,
        r#"{"username":"22BCE0001","saved_at_epoch_ms":1733200000000,"cookies":"JSESSIONID=abc123; SERVERID=node1","csrf_token":"csrf-legacy-1","registration_number":"22BCE0001","logged_in_at":1733199900}"#,
    );

    let cookies = Arc::new(TestCookies::default());
    let core = legacy_dir.open(Shared {
        cookies: SharedCookieSlot::new(cookies.clone()),
        ..Shared::default()
    });
    assert_eq!(core.signed_in_user("f".into()), Some("22BCE0001".into()));

    // Legacy cookies moved to the shared cookie store and cleared from session.json.
    let migrated = cookies.stored.lock().unwrap().join("; ");
    assert!(migrated.contains("JSESSIONID=abc123"));
    let rewritten: PersistedVtopSession =
        serde_json::from_str(&fs::read_to_string(legacy_dir.files.join(SESSION)).unwrap()).unwrap();
    assert_eq!(rewritten.cookies, None);
    assert_eq!(rewritten.csrf_token.as_deref(), Some("csrf-legacy-1"));
    assert_eq!(rewritten.registration_number.as_deref(), Some("22BCE0001"));
    assert_eq!(rewritten.logged_in_at, Some(1_733_199_900));

    // 2. Current v3.2.4 session.json with cookies: null keeps shared store cookies untouched.
    let current_dir = UpgradeDir::new("session-current");
    current_dir.write_file(ACCOUNT, r#"{"username":"22BCE0001","password":"pw"}"#);
    current_dir.write_file(
        SESSION,
        r#"{"username":"22BCE0001","saved_at_epoch_ms":1733200500000,"cookies":null,"csrf_token":"csrf-current-2","registration_number":"22BCE0001","logged_in_at":1733200400}"#,
    );
    let current_cookies = Arc::new(TestCookies::default());
    current_cookies
        .stored
        .lock()
        .unwrap()
        .push("JSESSIONID=already-in-store".into());

    let core2 = current_dir.open(Shared {
        cookies: SharedCookieSlot::new(current_cookies.clone()),
        ..Shared::default()
    });
    // Saved account without regno falls back to session.json's regno.
    assert_eq!(
        core2.saved_account("f".into()).unwrap().registration_number,
        Some("22BCE0001".into())
    );
    assert_eq!(*current_cookies.cleared.lock().unwrap(), 0);
    assert_eq!(
        current_cookies.stored.lock().unwrap().as_slice(),
        ["JSESSIONID=already-in-store"]
    );
}

#[test]
fn settings_json_v324_deserializes_with_all_fields_intact() {
    let dir = UpgradeDir::new("settings");
    dir.write_file(
        "settings.json",
        r#"{
            "show_skip_advice": false,
            "calculated_insights": true,
            "storage_note_seen": true,
            "otp_source": "Forwarding",
            "haptics": false,
            "auto_refresh": false,
            "show_background_errors": true,
            "timetable_view": "Weekly",
            "theme_mode": "Dark",
            "color_choice": "blue",
            "pure_black": true,
            "display_size": 110,
            "avatar_path": "/data/user/0/avatar.jpg",
            "nav_tabs": ["timetable", "attendance", "marks", "more"],
            "developer_enabled": true,
            "inspect_traffic": true,
            "http_engine": false,
            "background_sync": true,
            "live_updates": true,
            "class_mode": true,
            "assistant": true,
            "calendar_sync": true,
            "onboarded": true,
            "onboarding_pending": false,
            "student": "22BCE0001",
            "wrapped_seen": ["AP2024251"],
            "wrapped_hide_grades": ["AP2024251"],
            "wrapped_hide_name": true,
            "wrapped_hide_hostel": true,
            "sync_hours": 6,
            "sync_paused": "not_set_up",
            "sync_otp_misses": 2,
            "sync_course": "CSE2001",
            "notify_off": ["Calendar", "Files"],
            "tuned": {"dev_page_max_age_h": 12, "dev_fetch_lanes": 8},
            "vtop_compact": false,
            "vtop_desktop": true,
            "semester_picker": false,
            "outing_contact": "9876543210",
            "download_folder": {"Chosen": {"uri": "content://com.android.externalstorage/tree/vitapmate"}},
            "mess_timings": [{"start": 450, "end": 570}, {"start": 750, "end": 870}],
            "mess_sheet": "Veg Menu"
        }"#,
    );

    let store = SettingsStore::open(dir.files.to_string_lossy().into_owned());
    let s = store.get();
    assert!(!s.show_skip_advice);
    assert!(s.calculated_insights);
    assert!(s.storage_note_seen);
    assert_eq!(s.otp_source, Some(OtpSource::Forwarding));
    assert!(!s.haptics);
    assert!(!s.auto_refresh);
    assert!(s.show_background_errors);
    assert_eq!(s.timetable_view, TimetableViewMode::Weekly);
    assert_eq!(s.theme_mode, ThemeMode::Dark);
    assert_eq!(s.color_choice.as_deref(), Some("blue"));
    assert!(s.pure_black);
    assert_eq!(s.display_size, 110);
    assert_eq!(s.avatar_path.as_deref(), Some("/data/user/0/avatar.jpg"));
    assert_eq!(s.nav_tabs, vec!["timetable", "attendance", "marks", "more"]);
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
    assert_eq!(s.wrapped_seen, vec!["AP2024251"]);
    assert_eq!(s.wrapped_hide_grades, vec!["AP2024251"]);
    assert!(s.wrapped_hide_name);
    assert!(s.wrapped_hide_hostel);
    assert_eq!(s.sync_hours, 6);
    // Paused normalizes otp_misses back to 0 (represented by SyncHealth::Paused).
    assert_eq!(
        s.sync_health,
        SyncHealth::Paused {
            reason: PauseReason::NotSetUp
        }
    );
    assert_eq!(s.sync_course.as_deref(), Some("CSE2001"));
    assert_eq!(s.notify_off, vec![ChangeKind::Files, ChangeKind::Calendar]);
    assert_eq!(s.tunable(TunableKey::PageMaxAge), 12);
    assert_eq!(s.tunable(TunableKey::FetchLanes), 8);
    assert!(!s.vtop_compact);
    assert!(s.vtop_desktop);
    assert!(!s.semester_picker);
    assert_eq!(s.outing_contact.as_deref(), Some("9876543210"));
    assert_eq!(
        s.download_folder,
        DownloadFolder::Chosen {
            uri: "content://com.android.externalstorage/tree/vitapmate".into(),
        }
    );
    assert_eq!(
        s.mess_timings,
        Some(vec![
            MealWindow {
                start: 450,
                end: 570
            },
            MealWindow {
                start: 750,
                end: 870
            },
        ])
    );
    assert_eq!(s.mess_sheet.as_deref(), Some("Veg Menu"));
}

#[test]
fn device_json_v324_preserves_keys_tokens_and_clock_offset() {
    let dir = UpgradeDir::new("device");
    let seed = device_sig::generate_seed();
    let expected_pub = device_sig::public_key(&seed).unwrap();
    let expected_id = device_sig::device_id(&expected_pub).unwrap();
    let (seal_secret, seal_key) = mail_seal::generate_keypair();

    dir.write_file(
        "device.json",
        &format!(
            r#"{{
                "seed": "{seed}",
                "seal_secret": "{seal_secret}",
                "seal_key": "{seal_key}",
                "refresh": {{"server": "https://vmate.aster0.dev", "token": "rt-v324", "regno": "22BCE0001"}},
                "jwt": {{"server": "https://vmate.aster0.dev", "regno": "22BCE0001", "token": "jwt.body.sig", "expires_at_ms": 1900000000000}},
                "push_token": "fcm-token-abc",
                "clock_offset": -42
            }}"#
        ),
    );

    let core = dir.open(Shared::default());
    let device = core.device();
    assert_eq!(device.seed.expose(), seed);
    assert_eq!(device.seal_secret.expose(), seal_secret);
    assert_eq!(device.seal_key, seal_key);
    assert_eq!(device.clock_offset, -42);
    let refresh = device.refresh.unwrap();
    assert_eq!(refresh.server, "https://vmate.aster0.dev");
    assert_eq!(refresh.token.expose(), "rt-v324");
    assert_eq!(refresh.regno, "22BCE0001");
    let jwt = device.jwt.unwrap();
    assert_eq!(jwt.token.expose(), "jwt.body.sig");
    assert_eq!(jwt.expires_at_ms, 1_900_000_000_000);

    let (id, has_push) = core.registration();
    assert_eq!(id, expected_id);
    assert!(has_push);
}

#[tokio::test]
async fn regno_sharing_and_consent_json_v324_open_without_data_loss() {
    let dir = UpgradeDir::new("regno-consent");
    dir.write_file(
        ACCOUNT,
        r#"{"username":"22BCE0001","password":"pw","registration_number":"22BCE0001"}"#,
    );
    dir.write_file(
        REGNO_FILE,
        r#"{"answers":{"22BCE0001":"shared","22BCE0002":"declined"}}"#,
    );
    dir.write_file(
        CONSENT_FILE,
        r#"{"remembered":["route","account","handover"]}"#,
    );

    let core = dir.open(Shared::default());
    assert_eq!(core.regno_sharing("f".into()).await, RegnoSharing::Shared);
    // Legacy `"route"` entry is ignored cleanly on upgrade; `"account"` and `"handover"` survive.
    assert_eq!(
        core.cookie_consent_remembered("f".into()),
        vec![CookieKind::Account, CookieKind::Handover]
    );

    // Declined student reads as Declined.
    let dir2 = UpgradeDir::new("regno-declined");
    dir2.write_file(
        ACCOUNT,
        r#"{"username":"22BCE0002","password":"pw","registration_number":"22BCE0002"}"#,
    );
    dir2.write_file(
        REGNO_FILE,
        r#"{"answers":{"22BCE0001":"shared","22BCE0002":"declined"}}"#,
    );
    let core2 = dir2.open(Shared::default());
    assert_eq!(
        core2.regno_sharing("f".into()).await,
        RegnoSharing::Declined
    );
}

#[test]
fn forwarding_json_v324_active_and_waiting_with_confirmation_open_cleanly() {
    // 1. Active mailbox migrated from v2 (carries owner_claimed).
    let active_dir = UpgradeDir::new("forwarding-active");
    active_dir.write_file(
        FORWARDING_FILE,
        r#"{
            "server": "https://vmate.aster0.dev",
            "id": "mbx-active",
            "address": "otp+mbx-active@vmate.aster0.dev",
            "owner_claimed": true,
            "joined": true,
            "ready": true,
            "last_mail_at": 1733200000,
            "last_otp_at": 1733199500,
            "confirmation": null
        }"#,
    );
    let core = active_dir.open(Shared::default());
    match core.forwarding_status("f".into()) {
        Forwarding::On {
            address,
            last_otp_at,
            last_mail_at,
            readiness,
            uses,
            ..
        } => {
            assert_eq!(address, "otp+mbx-active@vmate.aster0.dev");
            assert_eq!(last_otp_at, Some(1_733_199_500));
            assert_eq!(last_mail_at, Some(1_733_200_000));
            assert_eq!(readiness, ForwardingReadiness::Ready);
            assert!(uses.usable_for_autofill);
            assert!(uses.ready_for_sync);
        }
        other => panic!("expected Forwarding::On, got {other:?}"),
    }

    // 2. Waiting mailbox holding a Gmail confirmation code + link.
    let waiting_dir = UpgradeDir::new("forwarding-waiting");
    waiting_dir.write_file(
        FORWARDING_FILE,
        r#"{
            "server": "https://vmate.aster0.dev",
            "id": "mbx-wait",
            "address": "otp+mbx-wait@vmate.aster0.dev",
            "joined": true,
            "ready": false,
            "last_mail_at": 1733200100,
            "last_otp_at": null,
            "confirmation": {
                "code": "98765432",
                "link": "https://mail-settings.google.com/mail/vf-abc_123",
                "requester": "student.22bce0001@vitapstudent.ac.in",
                "sent_at": 1733200100
            }
        }"#,
    );
    let core2 = waiting_dir.open(Shared::default());
    match core2.forwarding_status("f".into()) {
        Forwarding::Waiting {
            address,
            confirmation,
            readiness,
            uses,
            step,
            ..
        } => {
            assert_eq!(address, "otp+mbx-wait@vmate.aster0.dev");
            assert_eq!(readiness, ForwardingReadiness::NeedsFilter);
            assert!(uses.usable_for_autofill);
            assert!(uses.ready_for_sync);
            assert_eq!(step, SetupStep::Confirm);
            let confirmation = confirmation.expect("confirmation preserved");
            assert_eq!(
                confirmation.confirm_by,
                ConfirmBy::CodeAndLink {
                    code: "98765432".into(),
                    link: "https://mail-settings.google.com/mail/vf-abc_123".into(),
                }
            );
            assert_eq!(confirmation.sent_at, 1_733_200_100);
        }
        other => panic!("expected Forwarding::Waiting, got {other:?}"),
    }
}

#[test]
fn docs_index_json_v324_including_legacy_blank_uri_opens_cleanly() {
    let dir = UpgradeDir::new("docs-index");
    dir.write_file(
        "docs/index.json",
        r#"{
            "sort": "RecentlyAdded",
            "docs": [
                {
                    "id": "doc-saf",
                    "name": "Nov Mess Menu",
                    "file": "Nov Mess Menu.xlsx",
                    "uri": "content://com.android.externalstorage/document/1",
                    "kind": "Spreadsheet",
                    "size": 4096,
                    "source": "import",
                    "addedAt": 1733200000000,
                    "lastOpenedAt": 1733200500000,
                    "asMessMenu": true,
                    "page": 2,
                    "zoom": 1.25
                },
                {
                    "id": "doc-legacy",
                    "name": "Old Syllabus",
                    "file": "doc-legacy/Syllabus.pdf",
                    "uri": "",
                    "kind": "",
                    "size": 2048,
                    "addedAt": 1733100000000,
                    "zoom": 1
                },
                {
                    "name": "corrupt-without-id",
                    "file": "broken.pdf"
                }
            ]
        }"#,
    );

    let core = dir.open(Shared::default());
    assert_eq!(core.docs_sort("f".into()), DocSort::RecentlyAdded);
    let docs = core.docs("f".into());
    assert_eq!(docs.len(), 2);

    assert_eq!(docs[0].id, "doc-saf");
    assert_eq!(
        docs[0].uri.as_deref(),
        Some("content://com.android.externalstorage/document/1")
    );
    assert_eq!(docs[0].kind, DocKind::Spreadsheet);
    assert!(docs[0].as_mess_menu);
    assert_eq!(docs[0].page, 2);
    assert_eq!(docs[0].zoom, 1.25);

    assert_eq!(docs[1].id, "doc-legacy");
    assert_eq!(docs[1].uri, None);
    assert_eq!(docs[1].kind, DocKind::Pdf);
    assert_eq!(docs[1].source, "import");
    assert_eq!(docs[1].zoom, 1.0);
    assert_eq!(
        core.docs_active_mess_menu("f".into()).map(|d| d.id),
        Some("doc-saf".into())
    );
}

#[test]
fn semesters_and_semester_json_v324_open_cleanly() {
    let dir = UpgradeDir::new("semesters");
    dir.write_file(
        SEMESTERS,
        r#"{
            "semesters": [
                {"id": "AP2024255", "name": "Winter Semester 2024-25"},
                {"id": "AP2024251", "name": "Fall Semester 2024-25"}
            ],
            "update_time": 1733200000
        }"#,
    );
    dir.write_file(SELECTED, r#""AP2024255""#);

    let core = dir.open(Shared::default());
    assert_eq!(core.selected_semester().as_deref(), Some("AP2024255"));

    let cached = core.cached_semesters("f".into()).expect("cached semesters");
    assert_eq!(cached.selected.as_deref(), Some("AP2024255"));
    assert_eq!(cached.items.len(), 2);
    assert_eq!(cached.items[0].id, "AP2024255");
    assert_eq!(cached.items[0].name, "Winter Semester 2024-25");
    assert_eq!(cached.updated_at, 1_733_200_000);

    match core.semester_read_cache("f".into()) {
        SemesterState::Ready { semesters, .. } => {
            assert_eq!(semesters.selected.as_deref(), Some("AP2024255"));
            assert_eq!(semesters.items.len(), 2);
        }
        other => panic!("expected SemesterState::Ready, got {other:?}"),
    }
}

#[test]
fn changes_json_v324_and_legacy_format_zero_open_without_data_loss() {
    // 1. Current format-1 changes.json (with semester "-" sentinel for outings).
    let dir = UpgradeDir::new("changes-v1");
    dir.write_cache(
        CHANGES_FILE,
        r#"{
            "changes": [
                {
                    "id": "1733200000000-0",
                    "kind": "Attendance",
                    "at_ms": 1733200000000,
                    "title": "Digital Image Processing (Theory)",
                    "body": "Attendance below 75% · now 72%",
                    "course_key": "CSE4007.theory",
                    "semester": "AP2024255",
                    "urgent": true
                },
                {
                    "id": "1733199000000-0",
                    "kind": "Outing",
                    "at_ms": 1733199000000,
                    "title": "General outing",
                    "body": "Approved",
                    "course_key": null,
                    "semester": "-",
                    "urgent": false
                }
            ],
            "seen_ms": 1733199500000,
            "seen_kinds": {"Outing": 1733199500000},
            "notified_ms": 1733199000000,
            "semester": "AP2024255",
            "primed": ["AP2024255/attendance.json", "-/general_outing.json"],
            "format": 1
        }"#,
    );

    let core = dir.open(Shared::default());
    let changes = core.changes("f".into());
    assert_eq!(changes.len(), 2);
    assert_eq!(changes[0].kind, ChangeKind::Attendance);
    assert_eq!(changes[0].semester.as_deref(), Some("AP2024255"));
    assert!(changes[0].urgent);
    assert_eq!(changes[1].kind, ChangeKind::Outing);
    assert_eq!(changes[1].semester, None);
    assert_eq!(core.unseen_changes("f".into()), 1);

    // 2. Legacy format-0 changes.json (missing format/seen_kinds/notified_ms/urgent).
    let legacy_dir = UpgradeDir::new("changes-v0");
    legacy_dir.write_cache(
        CHANGES_FILE,
        r#"{
            "changes": [
                {
                    "id": "1733100000000-0",
                    "kind": "Attendance",
                    "at_ms": 1733100000000,
                    "title": "Attendance below 75%",
                    "body": "Computer Networks: now 71%",
                    "course_key": "CSE3001.theory",
                    "semester": "AP2024255"
                }
            ],
            "seen_ms": 0,
            "semester": "AP2024255",
            "primed": ["AP2024255/attendance.json"]
        }"#,
    );
    let legacy_core = legacy_dir.open(Shared::default());
    let migrated = legacy_core.changes("f".into());
    assert_eq!(migrated.len(), 1);
    assert_eq!(migrated[0].title, "Computer Networks");
    assert_eq!(migrated[0].body, "Attendance below 75% · now 71%");
    assert!(migrated[0].urgent);
}

#[test]
fn activity_jsonl_v324_loads_runs_newest_first_and_skips_corrupt_lines() {
    let dir = UpgradeDir::new("activity");
    let lines = [
        r#"{"id":"flow-1","flows":["flow-1"],"title":"Timetable","trigger":"Opened","t":1733199000000,"route":"Direct","steps":[{"label":"Timetable","state":"Done","t":1733199000000,"end":1733199001200,"pages":[{"name":"Timetable","status":"200","ms":850}]}]}"#,
        "not-valid-json-line",
        r#"{"id":"flow-2","flows":["flow-2","flow-2.otp"],"title":"Background sync","trigger":"Automatic","t":1733200000000,"route":"Server","fallback":"Proxy failed → Server","steps":[{"label":"Sign in","state":"Done","t":1733200000000,"end":1733200000900,"pages":[]},{"label":"Attendance","state":"Failed","t":1733200001000,"end":1733200003500,"reason":"timeout","pages":[{"name":"Attendance","status":"504","ms":2500}],"count":2}]}"#,
    ]
    .join("\n");
    dir.write_cache("activity.jsonl", &(lines + "\n"));

    let view = LogView::new(dir.cache.to_string_lossy().into_owned(), 500);
    let runs = view.runs(1_733_200_100_000, false, true);
    assert_eq!(runs.len(), 2);

    // Newest first.
    assert_eq!(runs[0].id, "flow-2");
    assert_eq!(runs[0].flows, vec!["flow-2", "flow-2.otp"]);
    assert_eq!(runs[0].route.as_deref(), Some("Server"));
    assert_eq!(runs[0].fallback.as_deref(), Some("Proxy failed → Server"));
    assert!(runs[0].failed);
    assert!(!runs[0].running);
    assert_eq!(runs[0].end_t, Some(1_733_200_003_500));
    assert_eq!(runs[0].steps.len(), 2);
    assert_eq!(runs[0].steps[1].count, 2);
    assert_eq!(runs[0].steps[1].reason.as_deref(), Some("timeout"));
    assert_eq!(runs[0].steps[1].pages.len(), 1);
    assert_eq!(runs[0].steps[1].pages[0].status, "504");

    assert_eq!(runs[1].id, "flow-1");
    assert!(!runs[1].failed);
    assert_eq!(runs[1].steps[0].count, 1);
    assert_eq!(runs[1].steps[0].pages[0].ms, Some(850));
}

#[tokio::test]
async fn full_v324_install_opens_all_files_together_without_data_loss() {
    let dir = UpgradeDir::new("full-v324");
    let seed = device_sig::generate_seed();
    let (seal_secret, seal_key) = mail_seal::generate_keypair();
    let reversed: String = "full-upgrade-pw".chars().rev().collect();

    dir.write_file(
        ACCOUNT,
        &format!(r#"{{"username":"22BCE0001","sealed":"k1:{reversed}","registration_number":"22BCE0001"}}"#),
    );
    dir.write_file(
        SESSION,
        r#"{"username":"22BCE0001","saved_at_epoch_ms":1733200000000,"cookies":null,"csrf_token":"csrf-all","registration_number":"22BCE0001","logged_in_at":1733199900}"#,
    );
    dir.write_file(
        "settings.json",
        r#"{"theme_mode":"Dark","display_size":110,"onboarded":true,"otp_source":"Gmail"}"#,
    );
    dir.write_file(
        "device.json",
        &format!(
            r#"{{"seed":"{seed}","seal_secret":"{seal_secret}","seal_key":"{seal_key}","clock_offset":5}}"#
        ),
    );
    dir.write_file(REGNO_FILE, r#"{"answers":{"22BCE0001":"shared"}}"#);
    dir.write_file(CONSENT_FILE, r#"{"remembered":["route"]}"#);
    dir.write_file(
        FORWARDING_FILE,
        r#"{"server":"https://vmate.aster0.dev","id":"mbx-1","address":"otp+mbx-1@vmate.aster0.dev","joined":true,"ready":true,"last_mail_at":1733200000,"last_otp_at":1733200000}"#,
    );
    dir.write_file(
        "docs/index.json",
        r#"{"sort":"NameAscending","docs":[{"id":"d1","name":"Menu","file":"Menu.xlsx","uri":"","kind":"","size":100,"addedAt":10,"asMessMenu":true}]}"#,
    );
    dir.write_file(
        SEMESTERS,
        r#"{"semesters":[{"id":"AP2024255","name":"Winter 2024-25"}],"update_time":1733200000}"#,
    );
    dir.write_file(SELECTED, r#""AP2024255""#);
    dir.write_cache(
        CHANGES_FILE,
        r#"{"changes":[{"id":"c1","kind":"Marks","at_ms":1733200000000,"title":"OS","body":"New marks · 28/30","course_key":null,"semester":"AP2024255","urgent":false}],"seen_ms":0,"semester":"AP2024255","primed":["AP2024255/marks.json"],"format":1}"#,
    );
    dir.write_cache(
        "activity.jsonl",
        "{\"id\":\"r1\",\"flows\":[\"r1\"],\"title\":\"Marks\",\"trigger\":\"Pulled\",\"t\":1733200000000,\"steps\":[{\"label\":\"Marks\",\"state\":\"Done\",\"t\":1733200000000,\"end\":1733200000500,\"pages\":[]}]}\n",
    );

    let core = dir.open(Shared {
        cipher: Some(Arc::new(TestCipher("k1"))),
        ..Shared::default()
    });

    assert_eq!(core.signed_in_user("f".into()), Some("22BCE0001".into()));
    assert_eq!(
        core.saved_password("f".into()),
        Some("full-upgrade-pw".into())
    );
    assert_eq!(core.settings.get().theme_mode, ThemeMode::Dark);
    assert_eq!(core.settings.get().otp_source, Some(OtpSource::Gmail));
    assert_eq!(core.device().clock_offset, 5);
    assert_eq!(core.regno_sharing("f".into()).await, RegnoSharing::Shared);
    // Legacy `consent.json` containing only `"route"` upgrades cleanly to empty.
    assert_eq!(core.cookie_consent_remembered("f".into()), Vec::new());
    // Legacy `route.json` with `"server"` or `"udp"` upgrades cleanly to `Route::Direct`.
    for legacy in [r#"{"route":"server"}"#, r#"{"route":"udp"}"#] {
        let route_dir = UpgradeDir::new("route-legacy");
        route_dir.write_file(crate::remote::route::FILE, legacy);
        let upgraded = route_dir.open(Shared::default());
        assert_eq!(
            upgraded.route_status("f".into()).chosen,
            vmate_domain::policy::route_plan::Route::Direct,
            "{legacy}"
        );
    }
    assert!(matches!(
        core.forwarding_status("f".into()),
        Forwarding::On { .. }
    ));
    assert_eq!(core.docs("f".into()).len(), 1);
    assert_eq!(core.docs("f".into())[0].uri, None);
    assert_eq!(core.selected_semester().as_deref(), Some("AP2024255"));
    assert_eq!(core.changes("f".into()).len(), 1);
    assert_eq!(
        LogView::new(dir.cache.to_string_lossy().into_owned(), 100)
            .runs(1_733_200_100_000, false, true)
            .len(),
        1
    );
}
