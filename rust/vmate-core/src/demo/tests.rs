use std::fs;

use vtop_client::spec;

use super::*;

#[test]
fn keys_name_semester_and_args() {
    assert_eq!(key("profile", None, &[]), "profile");
    assert_eq!(key("grades", Some("AP1"), &[]), "grades@AP1");
    assert_eq!(
        key(
            "full_attendance",
            Some("AP1"),
            &[("course_id", "C1"), ("type", "TH")]
        ),
        "full_attendance@AP1?course_id=C1&type=TH"
    );
}

#[tokio::test]
async fn demo_reads_sample_pages_and_never_calls_vtop() {
    let dir = std::env::temp_dir().join(format!("vmate-core-demo-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let bundle = r#"{"schema":1,"pages":{
        "semesters":{"semesters":[{"id":"AP1","name":"Fall 2026"}],"update_time":1},
        "biometric?date=01-Jul-2026":[]
    }}"#;
    fs::write(dir.join(FILE), bundle).unwrap();
    // Signed in without the sign-in, so the bundle written above stays (see edge_demo_signs_in_and_every_page_reads for Core::new).
    let account = Account {
        username: USERNAME.into(),
        password: PASSWORD.into(),
        registration_number: None,
    };
    let core = Core::for_test(&dir);
    let session = crate::Session::new(account.clone(), &core.shared).unwrap();
    core.install(session);
    core.write_account(&account, false);

    assert_eq!(
        core.account_status(),
        vmate_domain::account::AccountStatus::SignedIn {
            username: USERNAME.into(),
            standing: vmate_domain::account::Standing::Demo
        }
    );
    let semesters = core.fetch_semesters("demo-semesters".into()).await.unwrap();
    assert_eq!(semesters.items.len(), 1);
    // A page recorded for another day stands in for this one.
    assert!(
        core.demo_page::<Vec<Value>>("biometric", None, &[("date", "02-Jul-2026")])
            .await
            .is_some_and(|page| page.is_ok())
    );
    // Not recorded at all, and anything that needs a real session: never VTOP.
    assert_eq!(
        core.fetch_profile("demo-profile".into()).await.err(),
        Some(unavailable())
    );
    assert_eq!(
        core.web_session("demo-web".into(), false).await.err(),
        Some(unavailable())
    );
    core.ensure_fresh_session("demo-fresh".into(), 0)
        .await
        .unwrap();
}

/// The edge's demo (`/guides/demo.json`), as the app downloads it.
const EDGE_DEMO: &str = include_str!("../../../../backend/guides/demo.json");

/// `key`'s parts: the page's name, its semester and its arguments.
fn parts(key: &str) -> (&str, Option<&str>, Vec<(&str, &str)>) {
    let (page, query) = key.split_once('?').unwrap_or((key, ""));
    let (name, semester) = page
        .split_once('@')
        .map_or((page, None), |(name, semester)| (name, Some(semester)));
    let args = query
        .split('&')
        .filter(|arg| !arg.is_empty())
        .map(|arg| arg.split_once('=').unwrap_or((arg, "")))
        .collect();
    (name, semester, args)
}

/// Page `key` of the signed-in demo, as `spec`'s type: from the bundle as recorded, and as the
/// app reads it ([`Core::demo_page`]).
async fn read<T: DeserializeOwned>(core: &Core, spec: &spec::PageSpec<T>, key: &str, page: &Value) {
    if let Err(error) = serde_json::from_value::<T>(page.clone()) {
        panic!("{key} is not a {}: {error}", spec.name);
    }
    let (name, semester, args) = parts(key);
    assert_eq!(
        key,
        super::key(name, semester, &args),
        "{key} is not a demo key"
    );
    let read = core.demo_page::<T>(name, semester, &args).await;
    assert!(read.is_some_and(|page| page.is_ok()), "{key} not read");
}

#[tokio::test]
async fn edge_demo_signs_in_and_every_page_reads() {
    let dir = std::env::temp_dir().join(format!("vmate-core-edge-demo-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let data = dir.to_string_lossy().to_string();
    let cache = crate::tests::shared_cache();
    let core = Core::open("demo-new".into(), data, cache, crate::Shared::default()).unwrap();
    let account = Account {
        username: USERNAME.into(),
        password: PASSWORD.into(),
        registration_number: None,
    };
    let signed = core.open_demo(account, EDGE_DEMO.as_bytes().to_vec()).await;
    assert_eq!(signed, Ok(SignIn::Done));
    assert_eq!(
        core.account_status(),
        vmate_domain::account::AccountStatus::SignedIn {
            username: USERNAME.into(),
            standing: vmate_domain::account::Standing::Demo
        }
    );

    let bundle: Bundle = serde_json::from_str(EDGE_DEMO).unwrap();
    assert!(bundle.schema <= SCHEMA, "the edge's demo needs a newer app");
    assert!(!bundle.pages.is_empty());
    for name in spec::names() {
        assert!(
            bundle.pages.keys().any(|key| parts(key).0 == name),
            "backend/guides/demo.json has no {name} page, so the demo account can't show it"
        );
    }
    for (key, page) in &bundle.pages {
        // One arm per page in `spec::each`; a name the app doesn't know fails.
        macro_rules! pages {
            ($($spec:ident),* $(,)?) => {
                match parts(key).0 {
                    $(name if name == spec::$spec.name => read(&core, &spec::$spec, key, page).await,)*
                    name => panic!("{key}: no page {name}"),
                }
            };
        }
        pages!(
            SEMESTERS,
            ATTENDANCE,
            FULL_ATTENDANCE,
            TIMETABLE,
            MARKS,
            EXAM_SCHEDULE,
            GRADES,
            ACADEMIC_CALENDAR,
            GRADE_DETAILS,
            GRADE_HISTORY,
            BIOMETRIC,
            PROFILE,
            MENTOR,
            GENERAL_OUTING,
            WEEKEND_OUTING,
            COURSE_PAGE_COURSES,
            COURSE_PAGE_CLASSES,
            COURSE_PAGE_DETAIL,
            VACATION_OUTING,
            FACULTY_DIRECTORY,
            FACULTY_DETAIL,
        );
    }
    // The app's own readers, end to end.
    let semesters = core.fetch_semesters("demo-semesters".into()).await.unwrap();
    assert!(!semesters.items.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn demo_preview_stays_in_ram_and_preserves_saved_account() {
    let fs = Arc::new(crate::store::fs::InMemoryFs::new());
    let clock = Arc::new(crate::runtime::ManualClock::at(1_750_000_000_000));
    let runtime = Arc::new(crate::runtime::Runtime::simulated(clock));
    let fs_dyn: Arc<dyn crate::store::fs::FileSystem> = fs;
    let shared = crate::Shared::for_sim(fs_dyn.clone(), runtime.clone());
    let data = std::path::PathBuf::from("/sim/data");
    let cache = std::path::PathBuf::from("/sim/cache");
    let core = Core::open_with_fs_and_runtime(
        data.clone(),
        cache.clone(),
        fs_dyn.clone(),
        runtime.clone(),
        shared,
    )
    .unwrap();

    // Save a real student account on disk.
    let real = Account {
        username: "22BCE0001".into(),
        password: vmate_domain::foundations::secret::SecretString::from("secret-pw".to_owned()),
        registration_number: Some("22BCE0001".into()),
    };
    let session = crate::Session::new(real, &core.shared).unwrap();
    let slot = core.install(session);
    futures_lite::future::block_on(async {
        let guard = slot.read().await;
        core.save(&slot, &guard);
    });
    let account_path = data.join(crate::ACCOUNT);
    let account_before = fs_dyn.read_bytes(&account_path).unwrap();

    // Enter temporary demo preview with `follow_account` active: zero writes to disk,
    // serves demo pages from RAM, and lands straight in Ready (never races onto PickingSemester).
    core.clone().follow_account("follow".into());
    runtime.step_all();
    futures_lite::future::block_on(core.open_demo_preview("f", EDGE_DEMO.as_bytes().to_vec()))
        .unwrap();
    runtime.step_all();
    assert!(core.is_demo_preview());
    assert_eq!(
        core.current_phase(),
        vmate_domain::foundations::session_phase::AppPhase::Ready {
            user: USERNAME.into(),
        }
    );
    assert_eq!(core.signed_in_user("f".into()).as_deref(), Some(USERNAME));
    assert_eq!(
        core.saved_account("f".into())
            .as_ref()
            .map(|a| a.username.as_str()),
        Some(USERNAME)
    );
    assert_eq!(core.saved_password("f".into()), None);
    assert_eq!(
        core.account_status(),
        vmate_domain::account::AccountStatus::SignedIn {
            username: USERNAME.into(),
            standing: vmate_domain::account::Standing::Demo,
        }
    );
    // Semesters were pre-loaded & selected purely in RAM.
    assert!(core.cached_semesters("f".into()).is_some());
    assert!(!fs_dyn.exists(&data.join(FILE)));
    assert!(!fs_dyn.exists(&data.join(crate::SEMESTERS)));
    assert!(!fs_dyn.exists(&data.join(crate::SELECTED)));
    assert_eq!(fs_dyn.read_bytes(&account_path).unwrap(), account_before);

    // Signing out of preview restores the real saved account without touching disk credentials.
    futures_lite::future::block_on(core.sign_out("f".into(), false));
    runtime.step_all();
    assert!(!core.is_demo_preview());
    assert_eq!(
        core.signed_in_user("f".into()).as_deref(),
        Some("22BCE0001")
    );
    assert_eq!(fs_dyn.read_bytes(&account_path).unwrap(), account_before);

    // Reopening a fresh Core after preview also restores the real student cleanly.
    drop(core);
    let clock2 = Arc::new(crate::runtime::ManualClock::at(1_750_000_000_000));
    let runtime2 = Arc::new(crate::runtime::Runtime::simulated(clock2));
    let shared2 = crate::Shared::for_sim(fs_dyn.clone(), runtime2.clone());
    let reopened = Core::open_with_fs_and_runtime(data, cache, fs_dyn, runtime2, shared2).unwrap();
    assert_eq!(
        reopened.signed_in_user("f".into()).as_deref(),
        Some("22BCE0001")
    );
}

#[test]
fn open_demo_preview_rejects_future_schema_and_populates_ram_from_raw_bundle() {
    let fs = Arc::new(crate::store::fs::InMemoryFs::new());
    let clock = Arc::new(crate::runtime::ManualClock::at(1_750_000_000_000));
    let runtime = Arc::new(crate::runtime::Runtime::simulated(clock));
    let fs_dyn: Arc<dyn crate::store::fs::FileSystem> = fs;
    let shared = crate::Shared::for_sim(fs_dyn.clone(), runtime.clone());
    let data = std::path::PathBuf::from("/sim/data");
    let cache = std::path::PathBuf::from("/sim/cache");
    let core = Core::open_with_fs_and_runtime(data.clone(), cache, fs_dyn.clone(), runtime, shared)
        .unwrap();

    let future_schema = format!(
        r#"{{"schema":{},"pages":{{"semesters":{{"semesters":[{{"id":"AP1","name":"Fall 2026"}}],"update_time":1}}}}}}"#,
        SCHEMA + 1
    );
    let err =
        futures_lite::future::block_on(core.open_demo_preview("f", future_schema.into_bytes()))
            .unwrap_err();
    assert_eq!(
        err,
        CoreError::Other {
            reason: "Update Vitap Mate to use the demo account.".into(),
        }
    );
    assert!(!core.is_demo_preview());
    assert!(!fs_dyn.exists(&data.join(FILE)));
    assert!(!fs_dyn.exists(&data.join(crate::SEMESTERS)));
    assert!(!fs_dyn.exists(&data.join(crate::SELECTED)));

    let valid = format!(
        r#"{{"schema":{SCHEMA},"pages":{{
            "semesters":{{"semesters":[{{"id":"AP1","name":"Fall 2026"}},{{"id":"AP2","name":"Winter 2027"}}],"update_time":42}}
        }}}}"#
    );
    futures_lite::future::block_on(core.open_demo_preview("f", valid.into_bytes())).unwrap();
    assert!(core.is_demo_preview());

    let semesters_bytes = core
        .demo_preview_read(crate::SEMESTERS)
        .flatten()
        .expect("SEMESTERS pre-populated in RAM");
    let semesters: vtop_client::types::SemesterData =
        serde_json::from_slice(&semesters_bytes).unwrap();
    assert_eq!(semesters.semesters.len(), 2);
    assert_eq!(semesters.semesters[0].id, "AP1");

    let selected_bytes = core
        .demo_preview_read(crate::SELECTED)
        .flatten()
        .expect("SELECTED pre-populated in RAM");
    let selected: String = serde_json::from_slice(&selected_bytes).unwrap();
    assert_eq!(selected, "AP1");

    let cached = core.cached_semesters("f".into()).unwrap();
    assert_eq!(cached.items.len(), 2);
    assert!(!fs_dyn.exists(&data.join(FILE)));
    assert!(!fs_dyn.exists(&data.join(crate::SEMESTERS)));
    assert!(!fs_dyn.exists(&data.join(crate::SELECTED)));
}

#[test]
fn demo_rejects_malformed_or_missing_required_bundle_fields() {
    let fs = Arc::new(crate::store::fs::InMemoryFs::new());
    let clock = Arc::new(crate::runtime::ManualClock::at(1_750_000_000_000));
    let runtime = Arc::new(crate::runtime::Runtime::simulated(clock));
    let fs_dyn: Arc<dyn crate::store::fs::FileSystem> = fs;
    let shared = crate::Shared::for_sim(fs_dyn.clone(), runtime.clone());
    let core =
        Core::open_with_fs_and_runtime("/sim/data", "/sim/cache", fs_dyn, runtime, shared).unwrap();
    let account = Account {
        username: USERNAME.into(),
        password: vmate_domain::foundations::secret::SecretString::from(PASSWORD.to_owned()),
        registration_number: Some(USERNAME.into()),
    };

    for bad in [
        "{}",
        r#"{"schema":1}"#,
        r#"{"pages":{}}"#,
        r#"{"error":"bad"}"#,
        "not json",
    ] {
        assert!(
            futures_lite::future::block_on(core.open_demo_preview("f", bad.as_bytes().to_vec()))
                .is_err(),
            "open_demo_preview should reject {bad}"
        );
        assert!(
            futures_lite::future::block_on(
                core.open_demo(account.clone(), bad.as_bytes().to_vec())
            )
            .is_err(),
            "open_demo should reject {bad}"
        );
    }
}
