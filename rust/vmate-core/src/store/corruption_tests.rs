//! SQLite-style table-driven corruption matrix across all 9 persisted file types, plus
//! `InMemoryFs` power-loss crash, `ENOSPC` fault injection, and simulated restart tests.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use vmate_domain::forwarding::Forwarding;
use vmate_domain::foundations::docs::DocSort;
use vmate_domain::policy::consent::CookieKind;
use vmate_domain::policy::route_plan::Route;
use vmate_domain::policy::settings_rows::{SettingChange, Settings, ThemeMode};
use vtop_client::types::PersistedVtopSession;

use crate::community;
use crate::device::StoredDevice;
use crate::remote::{consent, edge, forwarding, route};
use crate::runtime::{ManualClock, Runtime};
use crate::settings::SettingsStore;
use crate::store::fs::{FileSystem, InMemoryFs, RealFs};
use crate::{ACCOUNT, ATTENDANCE, Core, PAGES, SELECTED, SEMESTERS, SESSION, Shared, TIMETABLE};

const SEM: &str = "AP2026";
const MARKS_FILE: &str = "marks.json";

const VALID_SEMESTERS: &str =
    r#"{"semesters":[{"id":"AP2026","name":"Fall 2026"}],"update_time":1}"#;
const VALID_SELECTED: &str = r#""AP2026""#;

const VALID_ACCOUNT: &str =
    r#"{"username":"22BCE0001","password":"pw","registration_number":"22BCE0001"}"#;
const VALID_SESSION: &str = r#"{"username":"22BCE0001","saved_at_epoch_ms":1700000000000,"cookies":"JSESSIONID=abc","csrf_token":"csrf-1","registration_number":"22BCE0001"}"#;
const VALID_SETTINGS: &str = r#"{"theme_mode":"Dark","display_size":110,"pure_black":true}"#;
const VALID_DEVICE: &str = r#"{"seed":"0000000000000000000000000000000000000000000000000000000000000001","seal_secret":"0000000000000000000000000000000000000000000000000000000000000002","seal_key":"0000000000000000000000000000000000000000000000000000000000000003","clock_offset":0}"#;
const VALID_CONSENT: &str = r#"{"remembered":["account"]}"#;
const VALID_FORWARDING: &str = r#"{"server":"https://vmate.aster0.dev","id":"mbx-1","address":"otp+mbx-1@vmate.aster0.dev","joined":true,"ready":true}"#;
const VALID_ROUTE: &str = r#"{"route":"proxy"}"#;
const VALID_DOCS_INDEX: &str = r#"{"sort":"NameAscending","docs":[{"id":"d1","name":"Syllabus","file":"Syllabus.pdf","uri":"content://doc/1","kind":"Pdf","size":1024,"source":"import","addedAt":1700000000000,"zoom":1.0}]}"#;
const VALID_ATTENDANCE: &str = r#"{"records":[{"serial":"1","category":"","course_name":"CSE1001 - Intro - ETH","course_code":"CSE1001","course_type":"ETH","faculty_detail":"","classes_attended":"9","total_classes":"10","attendance_percentage":"90","attendence_fat_cat":"","debar_status":"","course_id":"c1"}],"semester_id":"AP2026","update_time":42}"#;
const VALID_TIMETABLE: &str = r#"{"slots":[{"serial":"1","day":"MON","slot":"A1","course_code":"CSE1001","course_type":"ETH","room_no":"101","block":"AB1","start_time":"08:00","end_time":"08:50","name":"Intro","kind":"Theory","faculty":"","credits":"4"}],"courses":[],"semester_id":"AP2026","update_time":42}"#;
const VALID_MARKS: &str = r#"{"records":[{"serial":"1","coursecode":"CSE1001","coursetitle":"Intro","coursetype":"ETH","faculity":"","slot":"A1","marks":[]}],"semester_id":"AP2026","update_time":42}"#;
const VALID_COMMUNITY: &str = r#"{"server":"https://vmate.test.example","page":{"schema":1,"sections":[{"id":"s1","title":null,"projects":[{"id":"p1","name":"Block Finder","maker":"Student","kind":"app","url":"https://blocks.example/","size":"card"}]}]},"opened":{"p1":"blocks.example"}}"#;

struct ScratchDir {
    root: PathBuf,
    files: PathBuf,
    cache: PathBuf,
}

impl ScratchDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "vmate-core-corrupt-{tag}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        let files = root.join("files");
        let cache = root.join("cache");
        fs::create_dir_all(&files).unwrap();
        fs::create_dir_all(&cache).unwrap();
        Self { root, files, cache }
    }

    fn reset(&self) {
        let _ = fs::remove_dir_all(&self.files);
        let _ = fs::remove_dir_all(&self.cache);
        fs::create_dir_all(&self.files).unwrap();
        fs::create_dir_all(&self.cache).unwrap();
    }

    fn write(&self, rel: &str, bytes: &[u8]) {
        let path = self.files.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, bytes).unwrap();
    }

    fn boot(&self) -> Arc<Core> {
        let fs: Arc<dyn FileSystem> = Arc::new(RealFs::new());
        let clock = Arc::new(ManualClock::default());
        let runtime = Arc::new(Runtime::simulated(clock));
        let shared = Shared::for_sim(fs.clone(), runtime.clone());
        Core::open_with_fs_and_runtime(self.files.clone(), self.cache.clone(), fs, runtime, shared)
            .unwrap()
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Builds the full SQLite-style corruption vector set for a file's valid JSON payload:
/// empty, every prefix truncation boundary, invalid UTF-8/random bytes, wrong JSON top-level
/// types, and hostile / deeply nested / type-mismatched JSON payloads.
fn corruption_vectors(valid_json: &str) -> Vec<(String, Vec<u8>)> {
    let mut vectors: Vec<(String, Vec<u8>)> = Vec::new();

    // 1. Empty file.
    vectors.push(("empty".into(), Vec::new()));

    // 2. Every proper prefix boundary of the valid JSON payload (covering `{`, partial keys,
    //    partial values, missing closing `}`, etc.).
    let raw = valid_json.as_bytes();
    for len in 1..raw.len() {
        vectors.push((format!("prefix-{len}"), raw[..len].to_vec()));
    }

    // 3. Random / invalid UTF-8 bytes.
    vectors.push((
        "invalid-utf8".into(),
        vec![0xff, 0xfe, 0x00, 0x80, 0xc0, 0xaf, 0xed, 0xa0, 0x80],
    ));
    vectors.push(("nul-bytes".into(), vec![0x00; 32]));
    vectors.push((
        "json-with-bad-utf8".into(),
        b"{\"k\":\"\xff\xfe\"}".to_vec(),
    ));
    // Deterministic pseudo-random garbage (xorshift64).
    let mut rng: u64 = 0x5eed_cafe_1234_5678;
    let mut random_bytes = Vec::with_capacity(256);
    for _ in 0..256 {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        random_bytes.push((rng & 0xff) as u8);
    }
    vectors.push(("random-256".into(), random_bytes));

    // 4. Wrong JSON top-level types.
    for (name, payload) in [
        ("top-null", b"null".as_slice()),
        ("top-array", b"[]".as_slice()),
        ("top-number", b"123".as_slice()),
        ("top-string", b"\"string\"".as_slice()),
        ("top-true", b"true".as_slice()),
        ("top-false", b"false".as_slice()),
    ] {
        vectors.push((name.into(), payload.to_vec()));
    }

    // 5. Hostile values: nulls, negative version, unknown nested fields, deep nesting (both
    //    below and past serde_json's recursion limit), and wrong field types.
    vectors.push(("hostile-zoom-null".into(), b"{\"zoom\": null}".to_vec()));
    vectors.push(("hostile-version-neg".into(), b"{\"version\": -1}".to_vec()));
    vectors.push((
        "hostile-unknown-nested".into(),
        b"{\"unknown\":{\"a\":[1,2,null,true]},\"extra\":\"x\"}".to_vec(),
    ));
    vectors.push((
        "hostile-wrong-field-types".into(),
        b"{\"username\":123,\"saved_at_epoch_ms\":\"bad\",\"display_size\":\"big\",\"theme_mode\":null,\"seed\":false,\"remembered\":\"yes\",\"server\":99,\"route\":42,\"sort\":1,\"docs\":99,\"records\":\"not-a-list\",\"slots\":1}".to_vec(),
    ));
    for depth in [64_usize, 200_usize] {
        let mut nested = String::with_capacity(depth * 7 + 4);
        for _ in 0..depth {
            nested.push_str("{\"a\":");
        }
        nested.push_str("null");
        for _ in 0..depth {
            nested.push('}');
        }
        vectors.push((format!("hostile-nested-{depth}"), nested.into_bytes()));
    }

    vectors
}

enum MatrixHarness {
    /// Deterministic zero-disk harness for `FileSystem`-backed files.
    InMemory { fs: Arc<InMemoryFs>, dir: PathBuf },
    /// Real disk harness for `docs/index.json` (read/written directly via `std::fs` in `docs.rs`).
    RealDisk(ScratchDir),
}

impl MatrixHarness {
    fn reset(&mut self) {
        match self {
            Self::InMemory { fs, .. } => *fs = Arc::new(InMemoryFs::new()),
            Self::RealDisk(dir) => dir.reset(),
        }
    }

    fn write(&self, rel: &str, bytes: &[u8]) {
        match self {
            Self::InMemory { fs, dir } => fs.write_raw(dir.join(rel), bytes),
            Self::RealDisk(dir) => dir.write(rel, bytes),
        }
    }

    fn boot(&self) -> Arc<Core> {
        match self {
            Self::InMemory { fs, dir } => {
                let clock = Arc::new(ManualClock::default());
                Core::open_simulated(dir, fs.clone(), clock).unwrap()
            }
            Self::RealDisk(dir) => dir.boot(),
        }
    }
}

struct PersistedFileCase {
    name: &'static str,
    rel_path: &'static str,
    valid_json: &'static str,
    /// Uses real temp disk when the reader/writer bypasses `FileSystem` (`docs/index.json`).
    real_disk: bool,
    /// Optional sibling files needed so the boot / read path exercises this file (e.g.
    /// `semesters.json` + `semester.json` for cached pages, or `account.json` for `session.json`).
    prerequisites: &'static [(&'static str, &'static str)],
    /// Asserts safe default / None / empty cache on a freshly booted `Core` with corrupt content.
    assert_safe_default: fn(&Core, &str),
    /// Performs a subsequent valid write on `Core` and asserts it persists cleanly across a reboot.
    assert_subsequent_write: fn(&Core, &MatrixHarness, &str),
}

const MATRIX: &[PersistedFileCase] = &[
    PersistedFileCase {
        name: "account.json",
        rel_path: ACCOUNT,
        valid_json: VALID_ACCOUNT,
        real_disk: false,
        prerequisites: &[],
        assert_safe_default: |core, ctx| {
            assert_eq!(core.signed_in_user("f".into()), None, "{ctx}");
            assert!(core.read_account().is_none(), "{ctx}");
        },
        assert_subsequent_write: |core, harness, ctx| {
            let valid: serde_json::Value = serde_json::from_str(VALID_ACCOUNT).unwrap();
            core.try_write_plain(ACCOUNT, &valid).expect(ctx);
            let reopened = harness.boot();
            assert_eq!(
                reopened.signed_in_user("f".into()).as_deref(),
                Some("22BCE0001"),
                "{ctx}"
            );
        },
    },
    PersistedFileCase {
        name: "session.json",
        rel_path: SESSION,
        valid_json: VALID_SESSION,
        real_disk: false,
        prerequisites: &[(ACCOUNT, VALID_ACCOUNT)],
        assert_safe_default: |core, ctx| {
            assert!(
                core.read::<PersistedVtopSession>(SESSION).is_none(),
                "{ctx}"
            );
            assert_eq!(
                core.signed_in_user("f".into()).as_deref(),
                Some("22BCE0001"),
                "{ctx}"
            );
        },
        assert_subsequent_write: |core, harness, ctx| {
            let valid: PersistedVtopSession = serde_json::from_str(VALID_SESSION).unwrap();
            core.try_write_plain(SESSION, &valid).expect(ctx);
            let reopened = harness.boot();
            let saved = reopened
                .read::<PersistedVtopSession>(SESSION)
                .expect("session persisted");
            assert_eq!(saved.username, "22BCE0001", "{ctx}");
            assert_eq!(saved.cookies.as_deref(), Some("JSESSIONID=abc"), "{ctx}");
        },
    },
    PersistedFileCase {
        name: "settings.json",
        rel_path: "settings.json",
        valid_json: VALID_SETTINGS,
        real_disk: false,
        prerequisites: &[],
        assert_safe_default: |core, ctx| {
            assert_eq!(core.settings(), Settings::default(), "{ctx}");
        },
        assert_subsequent_write: |core, harness, ctx| {
            let updated = core.settings.set(SettingChange::ThemeMode {
                value: ThemeMode::Dark,
            });
            assert_eq!(updated.theme_mode, ThemeMode::Dark, "{ctx}");
            let reopened = harness.boot();
            assert_eq!(reopened.settings().theme_mode, ThemeMode::Dark, "{ctx}");
        },
    },
    PersistedFileCase {
        name: "device.json",
        rel_path: "device.json",
        valid_json: VALID_DEVICE,
        real_disk: false,
        prerequisites: &[],
        assert_safe_default: |core, ctx| {
            // Boot (`push_forwarding`) invokes `core.device()`, which recovers from corrupt
            // `device.json` by generating fresh keys with default empty refresh/jwt/offset.
            let device = core.device();
            assert!(!device.seed.is_empty(), "{ctx}");
            assert!(!device.seal_key.is_empty(), "{ctx}");
            assert!(device.refresh.is_none(), "{ctx}");
            assert!(device.jwt.is_none(), "{ctx}");
            assert_eq!(device.clock_offset, 0, "{ctx}");
        },
        assert_subsequent_write: |core, harness, ctx| {
            let valid: StoredDevice = serde_json::from_str(VALID_DEVICE).unwrap();
            core.try_write_plain("device.json", &valid).expect(ctx);
            let reopened = harness.boot();
            let persisted = reopened.device();
            assert_eq!(persisted.seed.expose(), valid.seed, "{ctx}");
            assert_eq!(persisted.seal_key, valid.seal_key, "{ctx}");
        },
    },
    PersistedFileCase {
        name: "consent.json",
        rel_path: consent::FILE,
        valid_json: VALID_CONSENT,
        real_disk: false,
        prerequisites: &[],
        assert_safe_default: |core, ctx| {
            assert_eq!(
                core.cookie_consent_remembered("f".into()),
                Vec::<CookieKind>::new(),
                "{ctx}"
            );
        },
        assert_subsequent_write: |core, harness, ctx| {
            let valid: serde_json::Value = serde_json::from_str(VALID_CONSENT).unwrap();
            core.try_write_plain(consent::FILE, &valid).expect(ctx);
            let reopened = harness.boot();
            assert_eq!(
                reopened.cookie_consent_remembered("f".into()),
                vec![CookieKind::Account],
                "{ctx}"
            );
        },
    },
    PersistedFileCase {
        name: "forwarding.json",
        rel_path: forwarding::FILE,
        valid_json: VALID_FORWARDING,
        real_disk: false,
        prerequisites: &[],
        assert_safe_default: |core, ctx| {
            assert!(
                matches!(core.forwarding_status("f".into()), Forwarding::Off { .. }),
                "{ctx}"
            );
        },
        assert_subsequent_write: |core, harness, ctx| {
            let valid: serde_json::Value = serde_json::from_str(VALID_FORWARDING).unwrap();
            core.try_write_plain(forwarding::FILE, &valid).expect(ctx);
            let reopened = harness.boot();
            assert!(
                matches!(
                    reopened.forwarding_status("f".into()),
                    Forwarding::On { .. }
                ),
                "{ctx}"
            );
        },
    },
    PersistedFileCase {
        name: "route.json",
        rel_path: route::FILE,
        valid_json: VALID_ROUTE,
        real_disk: false,
        prerequisites: &[],
        assert_safe_default: |core, ctx| {
            assert_eq!(core.route_status("f".into()).chosen, Route::Direct, "{ctx}");
        },
        assert_subsequent_write: |core, harness, ctx| {
            core.set_feature_flags_for_test(vmate_domain::shell::FeatureFlags::all_enabled());
            core.set_route("f".into(), Route::Proxy).expect(ctx);
            let reopened = harness.boot();
            assert_eq!(
                reopened.route_status("f".into()).chosen,
                Route::Proxy,
                "{ctx}"
            );
        },
    },
    PersistedFileCase {
        name: "docs/index.json",
        rel_path: "docs/index.json",
        valid_json: VALID_DOCS_INDEX,
        real_disk: true,
        prerequisites: &[],
        assert_safe_default: |core, ctx| {
            assert!(core.docs("f".into()).is_empty(), "{ctx}");
            assert_eq!(core.docs_sort("f".into()), DocSort::default(), "{ctx}");
        },
        assert_subsequent_write: |core, harness, ctx| {
            core.docs_sort_set("f".into(), DocSort::NameAscending);
            let reopened = harness.boot();
            assert_eq!(
                reopened.docs_sort("f".into()),
                DocSort::NameAscending,
                "{ctx}"
            );
        },
    },
    PersistedFileCase {
        name: "pages/<sem>/attendance.json",
        rel_path: "pages/AP2026/attendance.json",
        valid_json: VALID_ATTENDANCE,
        real_disk: false,
        prerequisites: &[(SEMESTERS, VALID_SEMESTERS), (SELECTED, VALID_SELECTED)],
        assert_safe_default: |core, ctx| {
            assert!(core.cached_attendance("f".into()).is_none(), "{ctx}");
        },
        assert_subsequent_write: |core, harness, ctx| {
            let valid: serde_json::Value = serde_json::from_str(VALID_ATTENDANCE).unwrap();
            let rel = format!("{PAGES}/{SEM}/{ATTENDANCE}");
            core.try_write_plain(&rel, &valid).expect(ctx);
            let reopened = harness.boot();
            let att = reopened.cached_attendance("f".into()).expect(ctx);
            assert_eq!(att.courses.len(), 1, "{ctx}");
            assert_eq!(att.courses[0].code, "CSE1001", "{ctx}");
        },
    },
    PersistedFileCase {
        name: "pages/<sem>/timetable.json",
        rel_path: "pages/AP2026/timetable.json",
        valid_json: VALID_TIMETABLE,
        real_disk: false,
        prerequisites: &[(SEMESTERS, VALID_SEMESTERS), (SELECTED, VALID_SELECTED)],
        assert_safe_default: |core, ctx| {
            assert!(core.cached_timetable("f".into()).is_none(), "{ctx}");
        },
        assert_subsequent_write: |core, harness, ctx| {
            let valid: serde_json::Value = serde_json::from_str(VALID_TIMETABLE).unwrap();
            let rel = format!("{PAGES}/{SEM}/{TIMETABLE}");
            core.try_write_plain(&rel, &valid).expect(ctx);
            let reopened = harness.boot();
            let tt = reopened.cached_timetable("f".into()).expect(ctx);
            assert_eq!(tt.slots.len(), 1, "{ctx}");
            assert_eq!(tt.slots[0].code, "CSE1001", "{ctx}");
        },
    },
    PersistedFileCase {
        name: "pages/<sem>/marks.json",
        rel_path: "pages/AP2026/marks.json",
        valid_json: VALID_MARKS,
        real_disk: false,
        prerequisites: &[(SEMESTERS, VALID_SEMESTERS), (SELECTED, VALID_SELECTED)],
        assert_safe_default: |core, ctx| {
            assert!(
                core.cached_marks("f".into(), String::new()).is_none(),
                "{ctx}"
            );
        },
        assert_subsequent_write: |core, harness, ctx| {
            let valid: serde_json::Value = serde_json::from_str(VALID_MARKS).unwrap();
            let rel = format!("{PAGES}/{SEM}/{MARKS_FILE}");
            core.try_write_plain(&rel, &valid).expect(ctx);
            let reopened = harness.boot();
            let marks = reopened.cached_marks("f".into(), String::new()).expect(ctx);
            assert_eq!(marks.courses.len(), 1, "{ctx}");
            assert_eq!(marks.courses[0].code, "CSE1001", "{ctx}");
        },
    },
    PersistedFileCase {
        name: "community.json",
        rel_path: community::FILE,
        valid_json: VALID_COMMUNITY,
        real_disk: false,
        prerequisites: &[(edge::SERVER_FILE, "https://vmate.test.example\n")],
        assert_safe_default: |core, ctx| {
            assert!(core.cached_community().is_none(), "{ctx}");
            assert!(
                !core.open_community(
                    "f".into(),
                    "p1".into(),
                    "https://blocks.example/".into(),
                    false
                ),
                "{ctx}"
            );
        },
        assert_subsequent_write: |core, harness, ctx| {
            let valid: serde_json::Value = serde_json::from_str(VALID_COMMUNITY).unwrap();
            core.try_write_plain(community::FILE, &valid).expect(ctx);
            let reopened = harness.boot();
            let page = reopened.cached_community().expect(ctx);
            assert_eq!(page.sections.len(), 1, "{ctx}");
            assert!(
                reopened.open_community(
                    "f".into(),
                    "p1".into(),
                    "https://blocks.example/".into(),
                    false
                ),
                "{ctx}"
            );
        },
    },
];

/// Single table-driven SQLite-style corruption matrix over all 9 persisted file categories.
#[test]
fn corruption_matrix_recovers_cleanly_across_all_persisted_files() {
    let mut mem_harness = MatrixHarness::InMemory {
        fs: Arc::new(InMemoryFs::new()),
        dir: PathBuf::from("/sim/matrix"),
    };
    let mut disk_harness = MatrixHarness::RealDisk(ScratchDir::new("matrix"));
    let mut total_cases = 0_usize;

    for case in MATRIX {
        let harness = if case.real_disk {
            &mut disk_harness
        } else {
            &mut mem_harness
        };
        let vectors = corruption_vectors(case.valid_json);
        for (vec_name, corrupt_bytes) in vectors {
            let ctx = format!("{} × {vec_name}", case.name);
            harness.reset();
            for (prereq_path, prereq_json) in case.prerequisites {
                harness.write(prereq_path, prereq_json.as_bytes());
            }
            harness.write(case.rel_path, &corrupt_bytes);

            let core = harness.boot();
            (case.assert_safe_default)(&core, &ctx);
            (case.assert_subsequent_write)(&core, harness, &ctx);
            total_cases += 1;
        }
    }

    assert!(
        total_cases > 1000,
        "expected exhaustive corruption matrix, ran {total_cases} cases"
    );
}

#[test]
fn in_memory_fs_corruption_and_truncation_recover_cleanly_on_simulated_core() {
    let fs = Arc::new(InMemoryFs::new());
    let dir = PathBuf::from("/sim/corrupt");
    let clock = Arc::new(ManualClock::default());

    fs.write_raw(dir.join(SEMESTERS), VALID_SEMESTERS.as_bytes());
    fs.write_raw(dir.join(SELECTED), VALID_SELECTED.as_bytes());
    let att_path = dir.join(PAGES).join(SEM).join(ATTENDANCE);
    fs.write_raw(&att_path, VALID_ATTENDANCE.as_bytes());
    fs.write_raw(dir.join("settings.json"), VALID_SETTINGS.as_bytes());
    fs.write_raw(dir.join(route::FILE), VALID_ROUTE.as_bytes());

    // Corrupt & truncate in place via InMemoryFs fault helpers.
    fs.truncate_file(&att_path, VALID_ATTENDANCE.len() / 2);
    fs.corrupt_file(dir.join("settings.json"), b"\xff\xfe\x00");
    fs.corrupt_file(dir.join(route::FILE), b"{\"version\": -1}");

    let core = Core::open_simulated(&dir, fs.clone(), clock.clone()).unwrap();
    assert_eq!(core.schedule.runtime.worker_count(), 0);
    assert!(core.cached_attendance("f".into()).is_none());
    assert_eq!(core.settings(), Settings::default());
    assert_eq!(core.route_status("f".into()).chosen, Route::Direct);

    // Subsequent writes succeed and survive a simulated restart on the same InMemoryFs.
    core.set_feature_flags_for_test(vmate_domain::shell::FeatureFlags::all_enabled());
    core.set_route("f".into(), Route::Proxy).unwrap();
    core.settings.set(SettingChange::PureBlack { value: true });
    let valid_att: serde_json::Value = serde_json::from_str(VALID_ATTENDANCE).unwrap();
    core.try_write_plain(&format!("{PAGES}/{SEM}/{ATTENDANCE}"), &valid_att)
        .unwrap();
    drop(core);

    let restarted = Core::open_simulated(&dir, fs, clock).unwrap();
    assert_eq!(restarted.route_status("f".into()).chosen, Route::Proxy);
    assert!(restarted.settings().pure_black);
    assert_eq!(
        restarted.cached_attendance("f".into()).unwrap().courses[0].code,
        "CSE1001"
    );
}

#[test]
fn in_memory_fs_power_loss_crash_preserves_previous_committed_files_and_sweeps_orphans() {
    let fs = Arc::new(InMemoryFs::new());
    let dir = PathBuf::from("/sim/crash");
    let clock = Arc::new(ManualClock::default());

    let core = Core::open_simulated(&dir, fs.clone(), clock.clone()).unwrap();
    core.set_feature_flags_for_test(vmate_domain::shell::FeatureFlags::all_enabled());
    core.set_route("f".into(), Route::Proxy).unwrap();
    core.settings.set(SettingChange::ThemeMode {
        value: ThemeMode::Dark,
    });
    let page_rel = format!("{PAGES}/{SEM}/{ATTENDANCE}");
    fs.write_raw(dir.join(SEMESTERS), VALID_SEMESTERS.as_bytes());
    fs.write_raw(dir.join(SELECTED), VALID_SELECTED.as_bytes());
    fs.create_dir_all(&dir.join(PAGES).join(SEM)).unwrap();
    let original_att: serde_json::Value = serde_json::from_str(VALID_ATTENDANCE).unwrap();
    core.try_write_plain(&page_rel, &original_att).unwrap();

    // 1. Power-loss mid-write on route.json: previous Route::Proxy survives intact.
    fs.crash_next_write();
    assert!(core.set_route("f".into(), Route::Direct).is_err());
    assert_eq!(
        fs.temp_files_in(&dir).len(),
        1,
        "crashed write leaves an uncommitted .tmp orphan"
    );

    // 2. Power-loss mid-write on settings.json: SettingsStore keeps Dark in memory AND on disk.
    fs.crash_next_write();
    let after_crash = core.settings.set(SettingChange::ThemeMode {
        value: ThemeMode::Light,
    });
    assert_eq!(after_crash.theme_mode, ThemeMode::Dark);
    assert_eq!(core.settings().theme_mode, ThemeMode::Dark);

    // 3. Power-loss mid-write on cached page: original attendance.json survives intact.
    fs.crash_next_write();
    let replacement = serde_json::json!({"records": [], "semester_id": SEM, "update_time": 99});
    let err = core.try_write_plain(&page_rel, &replacement).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::Interrupted);
    assert_eq!(fs.temp_files_in(&dir).len(), 3);

    // Simulated power-on restart over the SAME InMemoryFs: orphans swept, committed data intact.
    drop(core);
    let restarted = Core::open_simulated(&dir, fs.clone(), clock).unwrap();
    assert!(
        fs.temp_files_in(&dir).is_empty(),
        "restart must sweep all crash-leftover .tmp orphans"
    );
    assert_eq!(restarted.route_status("f".into()).chosen, Route::Proxy);
    assert_eq!(restarted.settings().theme_mode, ThemeMode::Dark);
    let att = restarted.cached_attendance("f".into()).unwrap();
    assert_eq!(att.courses.len(), 1);
    assert_eq!(att.courses[0].code, "CSE1001");
}

#[test]
fn in_memory_fs_enospc_leaves_in_memory_and_on_disk_state_uncorrupted() {
    let fs = Arc::new(InMemoryFs::new());
    let dir = PathBuf::from("/sim/enospc");
    let clock = Arc::new(ManualClock::default());

    let store = SettingsStore::open_with_fs(dir.clone(), fs.clone());
    let initial = store.set(SettingChange::ThemeMode {
        value: ThemeMode::Dark,
    });
    assert_eq!(initial.theme_mode, ThemeMode::Dark);

    // Inject ENOSPC: SettingsStore::set must NOT mutate in-memory current or overwrite disk.
    fs.fail_writes_enospc(true);
    let after_enospc = store.set(SettingChange::ThemeMode {
        value: ThemeMode::Light,
    });
    assert_eq!(after_enospc.theme_mode, ThemeMode::Dark);
    assert_eq!(store.get().theme_mode, ThemeMode::Dark);

    // Core::try_write_plain reports StorageFull and preserves previously committed file.
    fs.fail_writes_enospc(false);
    let core = Core::open_simulated(&dir, fs.clone(), clock.clone()).unwrap();
    core.set_feature_flags_for_test(vmate_domain::shell::FeatureFlags::all_enabled());
    core.set_route("f".into(), Route::Proxy).unwrap();
    let route_before = fs.read_raw(dir.join(route::FILE)).unwrap();

    fs.fail_writes_enospc(true);
    let write_err = core
        .try_write_plain(route::FILE, &serde_json::json!({"route": "direct"}))
        .unwrap_err();
    assert_eq!(write_err.kind(), io::ErrorKind::StorageFull);
    assert_eq!(fs.read_raw(dir.join(route::FILE)).unwrap(), route_before);

    // Once space is freed, writes succeed cleanly and survive restart.
    fs.fail_writes_enospc(false);
    let recovered = store.set(SettingChange::PureBlack { value: true });
    assert!(recovered.pure_black);
    let reopened = SettingsStore::open_with_fs(dir, fs);
    assert_eq!(reopened.get().theme_mode, ThemeMode::Dark);
    assert!(reopened.get().pure_black);
}
