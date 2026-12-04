use std::fs;

use crate::Core;
use vmate_domain::policy::settings_rows::SettingChange;

#[test]
fn another_student_loses_the_last_ones_photo_and_setup() {
    let dir = std::env::temp_dir().join(format!("vtop-ffi-teardown-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let core = Core::for_test(&dir);
    assert!(!core.is_another_student("22BCE0001".into()));
    let photo = dir.join("avatar.jpg");
    fs::write(&photo, b"jpg").unwrap();
    core.settings.set(SettingChange::Student {
        value: Some("22bce0001".into()),
    });
    core.settings.set(SettingChange::AvatarPath {
        value: Some(photo.to_string_lossy().into_owned()),
    });
    assert!(!core.is_another_student("22BCE0001".into()));
    assert!(core.is_another_student("22BCE0002".into()));
    core.forget_student("f".into());
    assert!(!photo.exists());
    let s = core.settings();
    assert_eq!((s.student, s.avatar_path), (None, None));
    let _ = fs::remove_dir_all(&dir);
}
