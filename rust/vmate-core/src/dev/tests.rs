use std::fs;

use super::*;
use crate::{ACCOUNT, SEMESTERS};

fn core(name: &str) -> (Core, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("vmate-core-dev-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let list = r#"{"semesters":[{"id":"AP1","name":"Fall"},{"id":"AP2","name":"Winter"}],"update_time":7}"#;
    fs::write(dir.join(SEMESTERS), list).unwrap();
    fs::write(dir.join(SELECTED), r#""AP1""#).unwrap();
    for semester in ["AP1", "AP2"] {
        fs::create_dir_all(dir.join(PAGES).join(semester).join(ATTENDANCE_DETAIL)).unwrap();
        fs::write(dir.join(PAGES).join(semester).join("marks_seen.json"), "{}").unwrap();
    }
    fs::write(dir.join(PAGES).join("profile.json"), "{}").unwrap();
    let core = Core::for_test(&dir);
    (core, dir)
}

#[test]
fn clear_cache_by_scope_keeps_list_and_pick() {
    let (core, dir) = core("cache");
    core.dev_clear_cache("f".into(), CacheScope::Semester)
        .unwrap();
    assert!(!dir.join(PAGES).join("AP1").exists());
    assert!(dir.join(PAGES).join("AP2").exists() && dir.join(PAGES).join("profile.json").exists());
    core.dev_clear_cache("f".into(), CacheScope::All).unwrap();
    assert!(!dir.join(PAGES).exists());
    assert!(dir.join(SEMESTERS).exists() && dir.join(SELECTED).exists());
    core.dev_reset_semester("f".into()).unwrap();
    assert_eq!(core.cached_semesters("f".into()).unwrap().selected, None);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn clear_session_keeps_the_account() {
    let (core, dir) = core("session");
    assert_eq!(
        core.dev_clear_session("f".into()).await,
        Err(CoreError::NotSignedIn)
    );
    let account = Account {
        username: "22BCE0001".into(),
        password: "pw-secret-1".into(),
        registration_number: None,
    };
    core.write_account(&account, false);
    fs::write(dir.join(SESSION), "{}").unwrap();
    let mut session = Session::new(account, &core.shared).unwrap();
    session.begin_otp("pending".into(), 7);
    core.install(session);

    core.dev_clear_session("f".into()).await.unwrap();
    assert!(!dir.join(SESSION).exists());
    assert!(!core.current().unwrap().read().await.is_awaiting_otp());
    assert_eq!(
        core.signed_in_user("f".into()).as_deref(),
        Some("22BCE0001")
    );
    assert!(dir.join(PAGES).join("AP1").exists());
    assert_eq!(core.dev_cookie_editor_json("f".into()).await, Ok(None));
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn set_account_replaces_only_the_credentials() {
    let (core, dir) = core("account");
    assert_eq!(
        core.dev_set_account("f".into(), "x".into(), String::new())
            .await,
        Err(CoreError::InvalidCredentials)
    );
    assert!(!dir.join(ACCOUNT).exists());

    // No account yet: one is made with just these (and the saved session's cookies).
    let session = r#"{"username":"22BCE0001","saved_at_epoch_ms":1,"cookies":"JSESSIONID=abc","registration_number":"22BCE7777"}"#;
    fs::write(dir.join(SESSION), session).unwrap();
    core.dev_set_account("f".into(), " 22bce0001 ".into(), "pw-1".into())
        .await
        .unwrap();
    let saved = core.read_account().unwrap();
    assert_eq!(
        (saved.username.as_str(), saved.password()),
        ("22BCE0001", Some("pw-1"))
    );

    // A rejected account with a session: only the credentials change, under any username.
    let rejected = saved.usable().unwrap();
    core.write_account(&rejected, true);
    core.current().unwrap().write().await.phase = crate::SessionPhase::PasswordRejected;
    fs::write(dir.join(crate::remote::forwarding::FILE), "{}").unwrap();
    core.dev_set_account("f".into(), "other".into(), "pw-2".into())
        .await
        .unwrap();
    let saved = core.read_account().unwrap();
    assert_eq!(
        (saved.username.as_str(), saved.password(), saved.rejected),
        ("OTHER", Some("pw-2"), false)
    );
    assert!(
        !core.current().unwrap().read().await.is_password_rejected(),
        "the next re-login tries them"
    );
    assert_eq!(fs::read_to_string(dir.join(SESSION)).unwrap(), session);
    let cookies = core.dev_cookie_editor_json("f".into()).await.unwrap();
    assert!(cookies.is_some_and(|json| json.contains("JSESSIONID")));
    for kept in [SEMESTERS, SELECTED, crate::remote::forwarding::FILE] {
        assert!(dir.join(kept).exists(), "{kept}");
    }
    assert!(dir.join(PAGES).join("AP1").join("marks_seen.json").exists());
    assert!(dir.join(PAGES).join("profile.json").exists());
    assert_eq!(
        core.cached_semesters("f".into())
            .unwrap()
            .selected
            .as_deref(),
        Some("AP1")
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn saved_attendance_cleared_and_histories_trimmed() {
    let (core, dir) = core("saved");
    let page = dir.join(PAGES).join("AP1");
    fs::write(page.join(ATTENDANCE), r#"{"records":[{"serial":"1","category":"","course_name":"A","course_code":"A","course_type":"ETH","faculty_detail":"","classes_attended":"1","total_classes":"1","attendance_percentage":"100","attendence_fat_cat":"","debar_status":"","course_id":"x"}],"semester_id":"AP1","update_time":1}"#).unwrap();
    assert!(core.dev_clear_attendance("f".into()).unwrap());
    assert_eq!(core.cached_attendance("f".into()).unwrap().courses.len(), 0);

    let record = |serial: &str, date: &str| json!({"serial": serial, "date": date, "slot": "A1", "day_time": "", "status": "Present", "remark": ""});
    let history = json!({
        "records": [record("1", "01-Jul-2026"), record("2", "03-Jul-2026"), record("3", "02-Jul-2026")],
        "semester_id": "AP1", "update_time": 1, "course_id": "x", "course_type": "ETH",
    });
    fs::write(
        page.join(ATTENDANCE_DETAIL).join("x.json"),
        history.to_string(),
    )
    .unwrap();
    fs::write(page.join(ATTENDANCE_DETAIL).join("empty.json"), json!({"records": [], "semester_id": "AP1", "update_time": 1, "course_id": "y", "course_type": "ETH"}).to_string()).unwrap();
    assert_eq!(core.dev_drop_latest_history("f".into()).unwrap(), 1);
    let left: FullAttendanceData =
        serde_json::from_slice(&fs::read(page.join(ATTENDANCE_DETAIL).join("x.json")).unwrap())
            .unwrap();
    let serials: Vec<_> = left.records.iter().map(|r| r.serial.as_str()).collect();
    assert_eq!(serials, ["1", "3"]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn forwarding_server_override() {
    let (core, dir) = core("server");
    let default = core.dev_forwarding_server("f".into());
    assert_eq!(default, edge::default_server());
    assert!(
        core.dev_set_forwarding_server("f".into(), Some("ftp://x".into()))
            .is_err()
    );
    // Non-loopback http:// is rejected in non-debuggable builds.
    assert!(
        core.dev_set_forwarding_server("f".into(), Some("http://example.com".into()))
            .is_err()
    );
    core.dev_set_forwarding_server("f".into(), Some(" https://server.example.com/ ".into()))
        .unwrap();
    assert_eq!(
        core.dev_forwarding_server("f".into()),
        "https://server.example.com"
    );
    core.dev_set_forwarding_server("f".into(), Some(" http://127.0.0.1:8787 ".into()))
        .unwrap();
    assert_eq!(
        core.dev_forwarding_server("f".into()),
        "http://127.0.0.1:8787"
    );
    core.dev_set_forwarding_server("f".into(), None).unwrap();
    assert_eq!(core.dev_forwarding_server("f".into()), default);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cookie_editor_shape_and_reuse_limit() {
    let cookies = cookie_editor("JSESSIONID=abc; =x; SERVERID=s1;loose");
    assert_eq!(cookies.len(), 2);
    assert_eq!(
        (cookies[0]["name"].as_str(), cookies[0]["id"].as_u64()),
        (Some("JSESSIONID"), Some(1))
    );
    assert_eq!(
        (cookies[1]["value"].as_str(), cookies[1]["id"].as_u64()),
        (Some("s1"), Some(3))
    );
    assert!(within(0, u64::MAX, 0));
    assert!(within(0, 30 * 60_000, 30));
    assert!(!within(0, 30 * 60_000 + 1, 30));
}

#[test]
fn saved_account_reads_back_the_username_and_password() {
    let (core, _dir) = core("saved_account");
    assert!(core.saved_account("f".into()).is_none());
    let account = Account {
        username: "22BCE0001".into(),
        password: "pw-1".into(),
        registration_number: None,
    };
    core.write_account(&account, true);
    // No Debug on SavedAccount, so a failing test never prints the password.
    let saved = core.saved_account("f".into()).unwrap();
    assert!(saved.username == "22BCE0001");
    assert_eq!(core.saved_password("f".into()).as_deref(), Some("pw-1"));
}

#[test]
fn accepted_password_is_kept_only_for_the_saved_account() {
    let (core, _dir) = core("keep_password");
    let saved = Account {
        username: "22BCE0001".into(),
        password: "old".into(),
        registration_number: None,
    };
    core.write_account(&saved, true);

    // Another username: the saved account stays as it is.
    core.keep_accepted_password(&Account {
        username: "22BCE0002".into(),
        password: "other".into(),
        registration_number: None,
    });
    let kept = core.read_account().unwrap();
    assert!(kept.username == "22BCE0001" && kept.password() == Some("old") && kept.rejected);

    // The same account with the new password VTOP accepted: saved, no longer rejected.
    core.keep_accepted_password(&Account {
        username: "22BCE0001".into(),
        password: "new".into(),
        registration_number: None,
    });
    let kept = core.read_account().unwrap();
    assert!(kept.password() == Some("new") && !kept.rejected);
}
