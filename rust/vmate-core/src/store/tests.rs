use std::fs;

use crate::remote::backend::identity::{KEPT_SIGN_OUT, Refresh};
use crate::remote::udp;
use crate::{Core, PAGES};

#[tokio::test]
async fn dropping_the_last_students_token_keeps_the_pages() {
    let dir = std::env::temp_dir().join(format!("vtop-ffi-last-pages-{}", std::process::id()));
    // A leftover from an earlier run, if any.
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join(PAGES).join("AP1")).unwrap();
    let core = Core::for_test(&dir);
    let page = format!("{PAGES}/AP1/marks.json");
    core.write_plain(&page, &serde_json::json!({ "records": [] }));
    // Set aside on another server: dropped without a call.
    core.write_plain(
        KEPT_SIGN_OUT,
        &Refresh {
            server: "https://elsewhere.invalid".into(),
            token: "t".into(),
            regno: "22BCE0002".into(),
        },
    );
    core.send_kept_sign_out("f").await;
    assert!(!core.at(KEPT_SIGN_OUT).exists());
    assert!(core.at(&page).exists());
    assert!(core.read_kept::<serde_json::Value>(&page).is_some());
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("vtop-ffi-{name}-{}", std::process::id()));
    // A leftover from an earlier run, if any.
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn writers_to_one_file_each_land_whole() {
    let dir = scratch("atomic-race");
    let path = dir.join("page.json");
    std::thread::scope(|scope| {
        for writer in 0..8 {
            let path = &path;
            scope.spawn(move || {
                for _ in 0..50 {
                    super::write_atomic(path, format!("{writer}").as_bytes()).unwrap();
                }
            });
        }
    });
    let last: u32 = fs::read_to_string(&path).unwrap().parse().unwrap();
    assert!(last < 8);
    assert_eq!(
        fs::read_dir(&dir).unwrap().count(),
        1,
        "a temporary file left"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn opening_removes_temporary_files_a_crash_left() {
    let dir = scratch("sweep");
    let pages = dir.join(PAGES).join("AP1").join("attendance_detail");
    fs::create_dir_all(&pages).unwrap();
    let wire = dir.join(udp::WIRE_DIR);
    fs::create_dir_all(&wire).unwrap();
    let own = std::process::id();
    let other = if own == 4321 { 4322 } else { 4321 };
    let orphans = [
        dir.join(format!("account.json.{other}.0.tmp")),
        dir.join(format!("account_token.json.{other}.7.tmp")),
        pages.join(format!("CSE1001.json.{other}.3.tmp")),
        // vtop-wire's own name before it took this one (`<stem>.tmp<pid>`), any pid.
        wire.join(format!("session.tmp{other}")),
        wire.join(format!("session.tmp{own}")),
    ];
    let kept = [
        // This process's own write, under way.
        dir.join(format!("account.json.{own}.1.tmp")),
        // Kotlin's writeAtomically: a nanosecond clock in place of the pid.
        dir.join("settings.json.81234567890123.4.tmp"),
        dir.join("notes.tmp"),
        dir.join("account.json"),
        wire.join("session.json"),
        wire.join("session.tmpx"),
        // The old vtop-wire name only counts in its own folder.
        dir.join(format!("account.tmp{other}")),
    ];
    for path in orphans.iter().chain(&kept) {
        fs::write(path, "x").unwrap();
    }
    Core::for_test(&dir).sweep_temporary();
    for path in &orphans {
        assert!(!path.exists(), "{} left", path.display());
    }
    for path in &kept {
        assert!(path.exists(), "{} removed", path.display());
    }
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_failed_write_leaves_no_temporary_file() {
    let dir = scratch("atomic-fail");
    // A folder can't be replaced by a file.
    let path = dir.join("page.json");
    fs::create_dir(&path).unwrap();
    fs::write(path.join("inside"), "x").unwrap();
    assert!(super::write_atomic(&path, b"{}").is_err());
    assert_eq!(
        fs::read_dir(&dir).unwrap().count(),
        1,
        "a temporary file left"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_store_cap_trims_each_store_to_its_share() {
    const MB: u64 = 1024 * 1024;
    // (bytes used per store, the sizes each is trimmed to)
    let cases: [(&[u64], Option<&[u64]>); 4] = [
        (&[], None),
        (&[10 * MB, 5 * MB, 5 * MB], None),
        (
            &[20 * MB, 10 * MB, 10 * MB],
            Some(&[5 * MB, 5 * MB / 2, 5 * MB / 2]),
        ),
        (&[0, 0, 21 * MB], Some(&[0, 0, 10 * MB])),
    ];
    for (used, trimmed) in cases {
        assert_eq!(
            super::store_shares(used).as_deref(),
            trimmed,
            "used {used:?}"
        );
    }
}
